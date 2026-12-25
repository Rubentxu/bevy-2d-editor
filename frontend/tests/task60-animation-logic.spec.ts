import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task60-animation-logic (TASK-60, B20-05) — animation × logic wiring.
 *
 * Seeded atlas (bridge import): 192×128 PNG, 64×64 cells:
 *   row 0: red | green | blue     row 1: yellow | magenta | cyan
 *
 * Scene clips (600 ms/frame): "walk" and "patrol" (red/green/blue loop,
 * marker "step" at 900 ms, cycle 1800 ms), "jump" (yellow/magenta/cyan
 * loop), "idle" (single cyan frame).
 *
 * Entities (all authored, logic via editor.LogicBinding):
 *   t60-a (-170, 150): walk + graph always→set_animation("jump")    [AC1 edit]
 *   t60-b (0, 150):    walk + graph marker(step)→set_animation("idle") [AC2]
 *   t60-g (-170,-150): walk auto-play + same marker graph            [AC2 Play]
 *   t60-d (170,-150):  walk + always→set_animation("nope")           [AC4]
 *   t60-e (0,-150):    no clip + always→set_animation("walk")        [AC4]
 *   t60-c (170, 150):  patrol, no logic — loop/pause/seek semantics  [AC2]
 *
 * Probes: canvas screenshots decoded in-page for visible colors, plus
 * `get_animation_state` (clip/frame/elapsed/playing/marker_fires) and the
 * captured console warnings for diagnostics. Every poll deadline exceeds
 * one full clip cycle (1800 ms) — no fixed-time single samples on loops.
 *
 * Config: playwright.task60.config.ts (port 5242).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t60-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 600;
const CYCLE_MS = FRAME_MS * 3;
const MARKER_MS = 900;

const POS = {
  a: { x: -170, y: 150 },
  b: { x: 0, y: 150 },
  c: { x: 170, y: 150 },
  g: { x: -170, y: -150 },
  e: { x: 0, y: -150 },
  d: { x: 170, y: -150 },
};

function log60(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK60[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.register_logic_graph_wasm === "function" &&
      typeof (window as any).__editorTest__.start_animation_clip === "function" &&
      typeof (window as any).__editorTest__.pause_animation_clip === "function" &&
      typeof (window as any).__editorTest__.resume_animation_clip === "function" &&
      typeof (window as any).__editorTest__.seek_animation_clip === "function" &&
      typeof (window as any).__editorTest__.get_animation_state === "function" &&
      typeof (window as any).__editorTest__.enter_play_mode === "function" &&
      typeof (window as any).__editorTest__.exit_play_mode === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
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

const isCyan = (c: Rgb | null) => !!c && c.r < 80 && c.g > 200 && c.b > 200;
const isYellow = (c: Rgb | null) => !!c && c.r > 200 && c.g > 200 && c.b < 80;
const isMagenta = (c: Rgb | null) => !!c && c.r > 200 && c.g < 80 && c.b > 200;

/** Poll the canvas until any predicate matches; deadline exceeds one cycle. */
async function expectAnyColor(
  page: Page,
  label: string,
  point: { x: number; y: number },
  preds: Array<(c: Rgb | null) => boolean>,
  timeoutMs = CYCLE_MS * 5,
): Promise<void> {
  let last: Rgb | null = null;
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    last = (await probeCanvas(page, { [label]: point }))[label];
    if (preds.some((p) => p(last))) return;
    await nextFrame(page);
  }
  log60("expectAnyColor-timeout", { label, sample: last });
  expect(
    preds.some((p) => p(last)),
    `${label} color: ${JSON.stringify(last)}`,
  ).toBe(true);
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

/** Poll animation state until the predicate holds or the deadline expires. */
async function pollState(
  page: Page,
  entityId: string,
  pred: (s: any) => boolean,
  label: string,
  timeoutMs = 20_000,
): Promise<any> {
  let state: any = null;
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    state = await animState(page, entityId);
    if (pred(state)) return state;
    await nextFrame(page);
  }
  expect(pred(state), `${label}: ${JSON.stringify(state)}`).toBe(true);
  return state;
}

async function waitFrame(
  page: Page,
  entityId: string,
  frame: number,
): Promise<any> {
  return pollState(
    page,
    entityId,
    (s) => s?.frame_index === frame,
    `${entityId} reached frame ${frame}`,
    20_000,
  );
}

function logicGraph(
  assetId: string,
  sensorType: string,
  sensorFields: Record<string, unknown>,
  sensorFromPort: string,
  clip: string,
): Record<string, unknown> {
  return {
    asset_id: assetId,
    logical_path: assetId,
    version: 1,
    builtin: false,
    extension_data: {},
    nodes: [
      {
        node_id: "sensor",
        role: "sensor",
        node_type_id: sensorType,
        field_values: sensorFields,
        controller_id: null,
      },
      {
        node_id: "actuator",
        role: "actuator",
        node_type_id: "actuator.set_animation",
        field_values: { clip },
        controller_id: null,
      },
    ],
    edges: [
      {
        from_node: "sensor",
        from_port: sensorFromPort,
        to_node: "actuator",
        to_port: "trigger",
      },
    ],
  };
}

function t60Entity(
  id: string,
  name: string,
  pos: { x: number; y: number },
  clip: string | null,
  autoPlay: boolean,
  graphId: string | null,
): Record<string, unknown> {
  const components: Array<Record<string, unknown>> = [
    { type_id: "editor.Name", values: { name } },
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x: pos.x, y: pos.y },
        rotation: 0,
        scale: { x: 1, y: 1 },
      },
    },
    {
      type_id: "editor.Sprite2D",
      values: {
        asset: ATLAS_NAME,
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
        ...(clip !== null ? { clip, clip_auto_play: autoPlay } : {}),
      },
    },
  ];
  if (graphId !== null) {
    components.push({
      type_id: "editor.LogicBinding",
      values: { asset_id: graphId, version: 1 },
    });
  }
  return { id, name, components };
}

const row0 = [
  { x: 0, y: 0, w: 64, h: 64 },
  { x: 64, y: 0, w: 64, h: 64 },
  { x: 128, y: 0, w: 64, h: 64 },
];
const row1 = [
  { x: 0, y: 64, w: 64, h: 64 },
  { x: 64, y: 64, w: 64, h: 64 },
  { x: 128, y: 64, w: 64, h: 64 },
];

const SCENE_CLIPS = [
  {
    name: "walk",
    atlas: ATLAS_NAME,
    frames: row0,
    frame_duration_ms: FRAME_MS,
    loop: true,
    markers: [{ name: "step", elapsed_ms: MARKER_MS }],
  },
  {
    name: "patrol",
    atlas: ATLAS_NAME,
    frames: row0,
    frame_duration_ms: FRAME_MS,
    loop: true,
    markers: [{ name: "step", elapsed_ms: MARKER_MS }],
  },
  {
    name: "jump",
    atlas: ATLAS_NAME,
    frames: row1,
    frame_duration_ms: FRAME_MS,
    loop: true,
  },
  {
    name: "idle",
    atlas: ATLAS_NAME,
    frames: [row1[2]],
    frame_duration_ms: FRAME_MS,
    loop: true,
  },
];

test.describe("TASK-60 animation x logic: SetAnimation intent and timed markers", () => {
  // TASK-387: pin the viewport this spec was written against (1600x1000,
  // DSF 1 — the original per-task config and playwright.cohort-wide.config
  // both carry it). probeCanvas maps world points 1:1 from the canvas
  // center, and the fixture entities sit at |y| = 150; under a 1280x720
  // default viewport the canvas is only ~292px tall, so those centers
  // fall off-canvas and every color sample reads null even though the
  // sprites render correctly. Pinning here keeps the spec green under
  // lanes that drop the config-level viewport (e.g. task340's).
  test.use({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1 });

  test("logic intent switches clip, marker event consumed by logic, pause/loop/seek semantics, diagnosed no-ops", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    const consoleTexts: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    page.on("console", (m) => consoleTexts.push(m.text()));

    const sawConsole = async (
      needle: string,
      timeoutMs = 20_000,
    ): Promise<void> => {
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        if (consoleTexts.some((t) => t.includes(needle))) return;
        await nextFrame(page);
      }
      log60("console-missing", { needle, tail: consoleTexts.slice(-30) });
      expect(consoleTexts.join("\n"), `console contains: ${needle}`).toContain(
        needle,
      );
    };

    await bootToEditor(page);

    // 1) Import the seeded atlas and register the four logic graphs.
    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(name, "image/png", bytes);
      },
      { b64: makeAtlasPngBase64(), name: ATLAS_NAME },
    );

    const graphs: Array<[string, Record<string, unknown>]> = [
      [
        "t60_jump_graph",
        logicGraph("t60_jump_graph", "sensor.always", {}, "tick", "jump"),
      ],
      [
        "t60_marker_graph",
        logicGraph(
          "t60_marker_graph",
          "sensor.animation_marker",
          { marker: "step" },
          "fired",
          "idle",
        ),
      ],
      [
        "t60_bad_graph",
        logicGraph("t60_bad_graph", "sensor.always", {}, "tick", "nope"),
      ],
      [
        "t60_nobind_graph",
        logicGraph("t60_nobind_graph", "sensor.always", {}, "tick", "walk"),
      ],
    ];
    for (const [assetId, graph] of graphs) {
      await page.evaluate(
        ({ id, json }: { id: string; json: string }) =>
          (window as any).__editorTest__.register_logic_graph_wasm(id, 1, json),
        { id: assetId, json: JSON.stringify(graph) },
      );
    }

    // 2) Load the fixture scene (clips + bindings + logic bindings).
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t60-scene",
        name: "t60-scene",
        animation_clips: SCENE_CLIPS,
        entities: [
          t60Entity("t60-a", "LogicA", POS.a, "walk", false, "t60_jump_graph"),
          t60Entity(
            "t60-b",
            "MarkerB",
            POS.b,
            "walk",
            false,
            "t60_marker_graph",
          ),
          t60Entity("t60-c", "PatrolC", POS.c, "patrol", false, null),
          t60Entity("t60-g", "PlayG", POS.g, "walk", true, "t60_marker_graph"),
          t60Entity("t60-e", "NoBindE", POS.e, null, false, "t60_nobind_graph"),
          t60Entity("t60-d", "BadClipD", POS.d, "walk", false, "t60_bad_graph"),
          // TASK-387: static floor for the Play-mode integrator
          // (TASK-147). Logic-bound entities spawn with Velocity and
          // gravity (1400 px/s^2) integrates them in Play; with no
          // floor sprite in the scene they fall until Play stops
          // (integrate_step in preview_runtime.rs), so G@idle left the
          // canvas before its marker could switch it. This floor has
          // no LogicBinding (hence no Velocity, so it counts as a
          // floor): atlas at natural 192x128, scale x3 -> 576 wide,
          // centered y=-252 puts its top edge at y=-188, just under
          // the bottom row's feet (centers y=-150, half-size 32), so
          // G lands and rests there still covering the probe point.
          {
            id: "t60-floor",
            name: "Floor",
            components: [
              { type_id: "editor.Name", values: { name: "Floor" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: -252 },
                  rotation: 0,
                  scale: { x: 3, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: ATLAS_NAME,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );
    // 3) AC1 (edit preview): A's logic intent switches walk → jump on its
    //    own at spawn evaluation; the canvas shows jump's row-1 colors.
    const aState = await pollState(
      page,
      "t60-a",
      (s) => s?.clip === "jump",
      "A switched to jump by logic",
    );
    log60("ac1-A-state", { aState });
    await expectAnyColor(page, "A@jump", POS.a, [isYellow, isMagenta, isCyan]);

    // B and G marker graphs stay silent until a real crossing (spawn
    // evaluation alone must not switch anything).
    expect(
      (await animState(page, "t60-b")).clip,
      "B idle until started",
    ).toBeNull();
    expect(
      (await animState(page, "t60-g")).clip,
      "G idle in edit mode",
    ).toBeNull();

    // 4) AC4 spawn-time diagnostics: undefined clip on D, no animation
    //    consumer on E. Both are explicit no-ops (no playback created).
    await sawConsole(
      "SetAnimation clip 'nope' is not defined for entity t60-d",
    );
    await sawConsole("no animation consumer");
    // Both spawn diagnostics above are the observable completion of the
    // spawn evaluation that would have created playback on D/E.
    expect(
      (await animState(page, "t60-d")).clip,
      "D gained no playback",
    ).toBeNull();
    expect(
      (await animState(page, "t60-e")).clip,
      "E gained no playback",
    ).toBeNull();
    log60("ac4-diagnostics", {
      relevant: consoleTexts.filter((t) => t.includes("[editor-core]")),
    });

    // 5) AC2 (edit preview): B plays walk; the "step" marker crossing at
    //    900 ms is consumed by B's logic, which switches B to idle (cyan).
    await page.evaluate(() => (window as any).__editorTest__.start_animation_clip("t60-b"));
    const bState = await pollState(
      page,
      "t60-b",
      (s) => s?.clip === "idle",
      "B switched to idle by marker event",
      CYCLE_MS * 6,
    );
    log60("ac2-B-state", { bState });
    await expectAnyColor(page, "B@idle", POS.b, [isCyan]);

    // 6) AC2 (Play mode consumer): G auto-plays walk on Play entry; its
    //    marker crossing re-evaluates logic in Play and switches to idle
    //    through the play-mode actuator consumer.
    await page.evaluate(() => (window as any).__editorTest__.enter_play_mode());
    const gState = await pollState(
      page,
      "t60-g",
      (s) => s?.clip === "idle",
      "G switched to idle in Play mode",
      25_000,
    );
    log60("ac2-G-play-state", { gState });
    await expectAnyColor(page, "G@idle", POS.g, [isCyan]);
    await page.evaluate(() => (window as any).__editorTest__.exit_play_mode());
    await pollState(
      page,
      "t60-g",
      (s) => s?.clip === null || s?.clip === undefined,
      "Play exit clears G playback",
    );
    await pollState(
      page,
      "t60-a",
      (s) => s?.clip === null || s?.clip === undefined,
      "Play exit clears A playback",
    );
    expect(
      (await animState(page, "t60-g")).clip,
      "Play exit clears G",
    ).toBeNull();
    expect(
      (await animState(page, "t60-a")).clip,
      "Play exit clears A",
    ).toBeNull();

    // 7) AC2 loop semantics on C (no logic attached): the marker fires
    //    once per lap — at least two more fires over the next two laps,
    //    never a per-frame burst.
    await page.evaluate(() => (window as any).__editorTest__.start_animation_clip("t60-c"));
    const cFirst = await pollState(
      page,
      "t60-c",
      (s) => s?.marker_fires >= 1 && s?.last_marker === "step",
      "C first marker fire",
      15_000,
    );
    const loopStart = Date.now();
    const loopEnd = await pollState(
      page,
      "t60-c",
      (s) => s?.marker_fires >= cFirst.marker_fires + 2,
      "C fired once per lap for two more laps",
      15_000,
    );
    const loopDelta = loopEnd.marker_fires - cFirst.marker_fires;
    log60("ac2-C-loop", {
      first: cFirst.marker_fires,
      end: loopEnd.marker_fires,
      delta: loopDelta,
      wallMs: Date.now() - loopStart,
    });
    expect(
      loopDelta,
      "exactly the per-lap fires, no burst",
    ).toBeLessThanOrEqual(4);
    expect(
      Date.now() - loopStart,
      "two laps of real time elapsed",
    ).toBeGreaterThan(CYCLE_MS + 1000);

    // 8) AC2 pause semantics: frozen clock, no emission while paused;
    //    resume continues from the frozen elapsed and fires naturally.
    await page.evaluate(() => (window as any).__editorTest__.pause_animation_clip("t60-c"));
    await pollState(
      page,
      "t60-c",
      (s) => s?.playing === false,
      "C reports paused",
    );
    const paused1 = await animState(page, "t60-c");
    expect(paused1.playing, "C reports paused").toBe(false);
    // Justified fixed wait: proving the clock stays frozen requires
    // letting more than one full cycle elapse while paused — no event
    // fires in that window to wait for, by design.
    await page.waitForTimeout(CYCLE_MS + 600);
    const paused2 = await animState(page, "t60-c");
    log60("ac2-C-paused", { paused1, paused2 });
    expect(paused2.marker_fires, "no fire while paused").toBe(
      paused1.marker_fires,
    );
    expect(
      Math.abs(paused2.elapsed_ms - paused1.elapsed_ms),
      "clock frozen while paused",
    ).toBeLessThan(1);

    await page.evaluate(() => (window as any).__editorTest__.resume_animation_clip("t60-c"));
    const resumed = await pollState(
      page,
      "t60-c",
      (s) => s?.marker_fires > paused2.marker_fires,
      "C fires again after resume",
      CYCLE_MS * 4,
    );
    expect(resumed.last_marker, "post-resume fire is the step marker").toBe(
      "step",
    );

    // 9) AC2 seek semantics: a large jump emits nothing for the markers
    //    it jumps over; only the next natural crossing fires (once).
    await page.evaluate(() => (window as any).__editorTest__.pause_animation_clip("t60-c"));
    await pollState(
      page,
      "t60-c",
      (s) => s?.playing === false,
      "C paused before seek",
    );
    const beforeSeek = await animState(page, "t60-c");
    await page.evaluate(
      (ms: number) => (window as any).__editorTest__.seek_animation_clip("t60-c", ms),
      CYCLE_MS * 3 + 1200,
    );
    await waitFrame(page, "t60-c", 2);
    // One presented frame past the seek: any erroneous emission for the
    // jumped-over markers would land on the seek tick / next frame.
    await nextFrame(page);
    const rightAfterSeek = await animState(page, "t60-c");
    log60("ac2-C-seek", { beforeSeek, rightAfterSeek });
    expect(
      rightAfterSeek.marker_fires,
      "seek emitted nothing for jumped-over markers",
    ).toBe(beforeSeek.marker_fires);
    const afterSeek = await pollState(
      page,
      "t60-c",
      (s) => s?.marker_fires > beforeSeek.marker_fires,
      "C fires on next natural crossing after seek",
      CYCLE_MS * 4,
    );
    expect(afterSeek.marker_fires, "exactly one fire after seek").toBe(
      beforeSeek.marker_fires + 1,
    );
    expect(afterSeek.last_marker, "post-seek fire is the step marker").toBe(
      "step",
    );

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
