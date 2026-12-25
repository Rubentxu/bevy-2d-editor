import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task419-clip-delete-assign (TASK-419) — delete/assign share the
 * model's document semantics with SDK/CLI/MCP (TASK-412 rename
 * pattern), exercised through the real editor page + WASM bridge:
 *
 * - assign of an undefined clip is rejected (`not found`) and writes
 *   nothing (the GUI bridge used to admit dangling bindings);
 * - assign of a defined clip writes `clip` + `clip_auto_play`;
 * - assign on an entity without Sprite2D is rejected;
 * - delete unbinds every bound entity (both keys), reports
 *   `linked_entities`/`linked_instances`, drops live playback, and a
 *   second delete is `not found`;
 * - clearing an assignment removes both keys (no residual autoplay).
 *
 * Config: playwright.full.config.ts project "wide" (dev server
 * :5173, reuseExistingServer).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t419-atlas.png";

function log419(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK419[${name}] ` + JSON.stringify(data));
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

/** Solid 64x64 RGBA PNG (the atlas content is irrelevant here). */
function makePngBase64(): string {
  const raw = Buffer.alloc(64 * (1 + 64 * 4));
  for (let y = 0; y < 64; y++) {
    const rowStart = y * (1 + 64 * 4);
    raw[rowStart] = 0;
    for (let x = 0; x < 64; x++) {
      const i = rowStart + 1 + x * 4;
      raw[i] = 200;
      raw[i + 1] = 40;
      raw[i + 2] = 40;
      raw[i + 3] = 255;
    }
  }
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", Buffer.from([0, 0, 0, 64, 0, 0, 0, 64, 8, 6, 0, 0, 0])),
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
      typeof (window as any).__editorTest__.upsert_animation_clip ===
        "function" &&
      typeof (window as any).__editorTest__.set_sprite_animation_clip ===
        "function" &&
      typeof (window as any).__editorTest__.delete_animation_clip ===
        "function" &&
      typeof (window as any).__editorTest__.start_animation_clip ===
        "function" &&
      typeof (window as any).__editorTest__.get_animation_state ===
        "function" &&
      typeof (window as any).__editorTest__.get_animation_clips ===
        "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

async function bridgeCall(
  page: Page,
  fn: string,
  args: unknown[],
): Promise<any> {
  return page.evaluate(
    async ([name, a]: [string, unknown[]]) => {
      const raw = await (window as any).__editorTest__[name](...a);
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    },
    [fn, args] as [string, unknown[]],
  );
}

async function spriteValues(page: Page, entityId: string): Promise<any> {
  const snap = await page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
  const ent = (snap?.entities ?? []).find((e: any) => e.id === entityId);
  return (ent?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  )?.values;
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

function spriteComponents(x: number, y: number) {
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
        asset: ATLAS_NAME,
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      },
    },
  ];
}

const WALK_CLIP = {
  name: "walk",
  atlas: ATLAS_NAME,
  frames: [
    { x: 0, y: 0, w: 64, h: 64 },
    { x: 64, y: 0, w: 64, h: 64 },
  ],
  frame_duration_ms: 400,
  loop: true,
};

test.describe("TASK-419 clip delete/assign shared semantics", () => {
  test("assign validates defined clip and writes autoplay; delete cascades and drops playback; clear leaves no residual", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(
          name,
          "image/png",
          bytes,
        );
      },
      { b64: makePngBase64(), name: ATLAS_NAME },
    );

    await page.evaluate(
      (scene) =>
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t419-scene",
        name: "t419-scene",
        entities: [
          {
            id: "t419-a",
            name: "A",
            components: [
              { type_id: "editor.Name", values: { name: "A" } },
              ...spriteComponents(-170, 80),
            ],
          },
          {
            id: "t419-b",
            name: "B",
            components: [
              { type_id: "editor.Name", values: { name: "B" } },
              ...spriteComponents(170, 80),
            ],
          },
          {
            id: "t419-c",
            name: "C",
            components: [
              { type_id: "editor.Name", values: { name: "C" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: -120 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      },
    );

    const upserted = await bridgeCall(page, "upsert_animation_clip", [
      JSON.stringify(WALK_CLIP),
    ]);
    log419("upsert-walk", { upserted });
    expect(upserted.ok, JSON.stringify(upserted)).toBe(true);

    // Assign of an undefined clip: rejected, nothing written.
    const ghost = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-a",
      "ghost",
      true,
    ]);
    log419("assign-ghost", { ghost });
    expect(ghost.ok).toBe(false);
    expect(String(ghost.error)).toContain("not found");
    await expect
      .poll(async () => (await spriteValues(page, "t419-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeUndefined();

    // Assign defined clips with explicit autoplay on both entities.
    const boundA = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-a",
      "walk",
      false,
    ]);
    expect(boundA.ok, JSON.stringify(boundA)).toBe(true);
    const boundB = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-b",
      "walk",
      true,
    ]);
    expect(boundB.ok, JSON.stringify(boundB)).toBe(true);
    await expect
      .poll(async () => (await spriteValues(page, "t419-a"))?.clip_auto_play, {
        timeout: 15_000,
      })
      .toBe(false);
    await expect
      .poll(async () => (await spriteValues(page, "t419-b"))?.clip_auto_play, {
        timeout: 15_000,
      })
      .toBe(true);

    // Entity without Sprite2D: rejected.
    const noSprite = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-c",
      "walk",
      true,
    ]);
    log419("assign-no-sprite", { noSprite });
    expect(noSprite.ok).toBe(false);
    expect(String(noSprite.error)).toContain("editor.Sprite2D");

    // Live playback on A, then delete: playback must be dropped.
    await page.evaluate(() =>
      (window as any).__editorTest__.start_animation_clip("t419-a"),
    );
    await expect
      .poll(async () => (await animState(page, "t419-a"))?.clip, {
        timeout: 15_000,
      })
      .toBe("walk");

    const deleted = await bridgeCall(page, "delete_animation_clip", ["walk"]);
    log419("delete-walk", { deleted });
    expect(deleted.ok, JSON.stringify(deleted)).toBe(true);
    expect(deleted.linked_entities).toEqual(["t419-a", "t419-b"]);
    expect(deleted.linked_instances).toEqual([]);

    // Both bindings fully cleared (clip and clip_auto_play), the
    // definition is gone, and playback state was dropped.
    for (const id of ["t419-a", "t419-b"]) {
      await expect
        .poll(async () => (await spriteValues(page, id))?.clip, {
          timeout: 15_000,
        })
        .toBeUndefined();
      const values = await spriteValues(page, id);
      expect(
        values?.clip_auto_play,
        `${id} clip_auto_play removed`,
      ).toBeUndefined();
    }
    const clips = await bridgeCall(page, "get_animation_clips", []);
    expect(Array.isArray(clips) && clips.length === 0).toBe(true);
    await expect
      .poll(async () => (await animState(page, "t419-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();

    // Second delete: not found.
    const deletedAgain = await bridgeCall(page, "delete_animation_clip", [
      "walk",
    ]);
    expect(deletedAgain.ok).toBe(false);
    expect(String(deletedAgain.error)).toContain("not found");

    // Clear path: re-create + bind, then unbind with "" — neither
    // key survives.
    const reUpserted = await bridgeCall(page, "upsert_animation_clip", [
      JSON.stringify(WALK_CLIP),
    ]);
    expect(reUpserted.ok, JSON.stringify(reUpserted)).toBe(true);
    const rebound = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-a",
      "walk",
      true,
    ]);
    expect(rebound.ok, JSON.stringify(rebound)).toBe(true);
    await expect
      .poll(async () => (await spriteValues(page, "t419-a"))?.clip, {
        timeout: 15_000,
      })
      .toBe("walk");
    const cleared = await bridgeCall(page, "set_sprite_animation_clip", [
      "t419-a",
      "",
      true,
    ]);
    expect(cleared.ok, JSON.stringify(cleared)).toBe(true);
    await expect
      .poll(async () => (await spriteValues(page, "t419-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeUndefined();
    const afterClear = await spriteValues(page, "t419-a");
    expect(afterClear?.clip_auto_play).toBeUndefined();
    log419("done", { pageErrors });
  });
});
