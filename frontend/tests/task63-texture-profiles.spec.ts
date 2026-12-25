import { test, expect, type Page } from "@playwright/test";
import { createHash } from "node:crypto";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task63-texture-profiles (TASK-63, B20-08) — texture profiles as asset
 * sidecar metadata; sampler-only effect, original conserved.
 *
 * Seeded scene (bridge-direct, TASK-57 pattern):
 *   - PNG 32×32 (`t63-hero.png`): left half black, right half white,
 *     imported via `import_asset_file` into OPFS `resources/`.
 *   - Entity `t63-hero` at (0,0) with Transform scale 4 (128px quad,
 *     4px texels) and Sprite2D.asset = t63-hero.png.
 *
 * Evidence per AC:
 *   AC1 metadata: get_texture_profile returns source, sha256 fingerprint
 *     of the exact imported bytes, profile + version, no derived.
 *   AC2 sampling: pixel-art applied through the Inspector control →
 *     diagnostics filter=nearest + hard edge scanline (no gray texels);
 *     illustration → filter=linear + blended edge (gray texels). Scene
 *     snapshot keeps Sprite2D.asset = original throughout.
 *   AC3 detection: missing derived → reason=derived_missing, original
 *     still shown; source bytes replaced (v2 inverted) → reason=
 *     source_changed, v2 original shown (not magenta, not stale v1).
 *   AC4 persistence: save + full page reload + load keeps the recorded
 *     metadata and the applied sampling; file id stays the path.
 *
 * Config: playwright.task63.config.ts (port 5225).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t63-hero.png";
const ENTITY_ID = "t63-hero";
const IMG = 32;
const SCALE = 4;

const T0 = Date.now();
function log63(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK63[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
  );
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

/** 32×32 RGBA PNG. v1: left black / right white. v2: inverted. */
function makeHeroPng(inverted: boolean): Buffer {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(IMG, 0);
  ihdr.writeUInt32BE(IMG, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc(IMG * (1 + IMG * 4));
  for (let y = 0; y < IMG; y++) {
    const rowStart = y * (1 + IMG * 4);
    raw[rowStart] = 0;
    for (let x = 0; x < IMG; x++) {
      const i = rowStart + 1 + x * 4;
      const left = x < IMG / 2;
      const white = inverted ? left : !left;
      const v = white ? 255 : 0;
      raw[i] = v;
      raw[i + 1] = v;
      raw[i + 2] = v;
      raw[i + 3] = 255;
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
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
      typeof (window as any).__editorTest__.get_texture_profile === "function" &&
      typeof (window as any).__editorTest__.set_texture_profile === "function" &&
      typeof (window as any).__editorTest__.get_texture_profile_diagnostics === "function" &&
      typeof (window as any).__editorTest__.hot_reload_asset_wasm === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

interface ScanlineProbe {
  leftMean: number;
  rightMean: number;
  edgeGrays: number;
  /** Luminance at world x ∈ [-24,24] on the sampled row (failure evidence). */
  raw?: (number | null)[];
}

/** CSS px below canvas center for the sampled row. The center row passes
 *  through the editor origin gizmo (circle + diameter line drawn at the
 *  entity origin, radius ≈13px): its anti-aliased pixels fall in the edge
 *  window with subpixel-phase-dependent values (stable false grays under
 *  nearest in CI). The fixture texture rows are uniform and the sprite is
 *  128px tall, so +24 stays inside the sprite and clear of the gizmo. */
const SCANLINE_ROW_OFFSET_CSS = 24;

/** Screenshot the canvas and scan one row across the sprite band
 *  (world x ∈ [-60,60], 1 unit ≈ 1 CSS px at scale 1):
 *  mean brightness of each half plus intermediate-gray pixels near the
 *  texture edge (x ∈ [-8,8]) — the sampling signature. */
async function probeScanline(page: Page): Promise<ScanlineProbe> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  const result = await page.evaluate(
    async ({ b64, boxWidth, boxHeight, rowOffset }) => {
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
      const cx = boxWidth / 2;
      const cy = boxHeight / 2;
      const row = Math.round((cy + rowOffset) * scaleY);
      const lumAt = (worldX: number) => {
        const ix = Math.round((cx + worldX) * scaleX);
        if (ix < 0 || ix >= bitmap.width || row < 0 || row >= bitmap.height)
          return null;
        const o = (row * bitmap.width + ix) * 4;
        return data[o]; // r == g == b for this fixture (or magenta: r high)
      };
      let leftSum = 0;
      let leftN = 0;
      let rightSum = 0;
      let rightN = 0;
      let edgeGrays = 0;
      for (let wx = -60; wx <= 60; wx++) {
        const v = lumAt(wx);
        if (v === null) continue;
        if (wx >= -60 && wx <= -16) {
          leftSum += v;
          leftN++;
        } else if (wx >= 16 && wx <= 60) {
          rightSum += v;
          rightN++;
        }
        if (wx >= -8 && wx <= 8 && v > 40 && v < 215) edgeGrays++;
      }
      const raw: (number | null)[] = [];
      for (let wx = -24; wx <= 24; wx++) raw.push(lumAt(wx));
      return {
        leftMean: leftN ? leftSum / leftN : -1,
        rightMean: rightN ? rightSum / rightN : -1,
        edgeGrays,
        raw,
      };
    },
    {
      b64: shot.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      rowOffset: SCANLINE_ROW_OFFSET_CSS,
    },
  );
  return result as ScanlineProbe;
}

async function profileDiagnostics(page: Page): Promise<any[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.get_texture_profile_diagnostics();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function heroDiagnostic(page: Page): Promise<any | undefined> {
  const diags = await profileDiagnostics(page);
  return diags.find((d: any) => d.asset === HERO_NAME);
}

async function waitForHeroDiagnostic(
  page: Page,
  predicate: (d: any) => boolean,
  label: string,
): Promise<any> {
  let last: any;
  try {
    await expect
      .poll(
        async () => {
          last = await heroDiagnostic(page);
          return !!last && predicate(last);
        },
        {
          timeout: 30_000,
          intervals: [500],
          message: `hero diagnostic (${label})`,
        },
      )
      .toBe(true);
  } catch (e) {
    log63(`diag-timeout-${label}`, { last });
    throw e;
  }
  log63(`diag-${label}`, { diagnostic: last });
  return last;
}

/** Poll the on-screen scanline until it matches `predicate`.
 *  The Rust diagnostic flips when the sampler state changes, but the
 *  canvas can still present the previous frame (under CI load, more
 *  than one frame later), so a single screenshot races the renderer.
 *  Same deadline/polling shape as waitForHeroDiagnostic; the asserted
 *  pixel criteria are unchanged — the edge must really appear. */
async function waitForScanline(
  page: Page,
  predicate: (p: ScanlineProbe) => boolean,
  label: string,
): Promise<ScanlineProbe> {
  let last: ScanlineProbe | undefined;
  try {
    await expect
      .poll(
        async () => {
          last = await probeScanline(page);
          return predicate(last);
        },
        {
          timeout: 30_000,
          intervals: [500],
          message: `scanline (${label})`,
        },
      )
      .toBe(true);
  } catch (e) {
    log63(`scanline-timeout-${label}`, { last });
    throw e;
  }
  return last!;
}

/** Apply a profile through the Inspector control.
 *  React controlled selects track the DOM value and can swallow
 *  Playwright's direct value assignment, so set the value through the
 *  native prototype setter and dispatch input/change — the handler,
 *  service, and WASM path exercised afterwards are the real ones.
 *  The dispatch is re-issued while polling: an inspector refresh can
 *  replace the select node between query and dispatch (probed in
 *  TASK-63: a one-shot dispatch landed on a detached node and the
 *  controlled value reverted). */
async function applyProfileViaUi(
  page: Page,
  target: "pixel_art" | "illustration",
): Promise<void> {
  const select = page.locator('[data-testid="texture-profile-select"]');
  await expect(select).toBeVisible({ timeout: 30_000 });
  await expect(select).toBeEnabled({ timeout: 30_000 });
  let domValue = "(missing)";
  let status: string | null = null;
  for (let attempt = 0; attempt < 20; attempt++) {
    const read = await page.evaluate((value: string) => {
      const el = document.querySelector<HTMLSelectElement>(
        '[data-testid="texture-profile-select"]',
      );
      if (!el) throw new Error("texture-profile-select not found");
      if (el.value !== value && !el.disabled) {
        const setter = Object.getOwnPropertyDescriptor(
          window.HTMLSelectElement.prototype,
          "value",
        )!.set!;
        setter.call(el, value);
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }
      const statusEl = document.querySelector(
        '[data-testid="texture-profile-status"]',
      );
      return {
        domValue: el.value,
        status: statusEl ? statusEl.textContent : null,
      };
    }, target);
    domValue = read.domValue;
    status = read.status;
    if (status !== null && status.startsWith(target)) break;
    // Observable retry pacing: give the dispatched change one poll
    // window to land in the status line before re-dispatching.
    await expect(page.locator('[data-testid="texture-profile-status"]'))
      .toContainText(target, { timeout: 500 })
      .catch(() => undefined);
  }
  const error = await page
    .locator('[data-testid="texture-profile-error"]')
    .textContent({ timeout: 1000 })
    .catch(() => null);
  log63("ui-apply", { target, domValue, status, error });
}

async function getProfile(page: Page): Promise<any> {
  return page.evaluate(async (id: string) => {
    const raw = await (window as any).__editorTest__.get_texture_profile(id);
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.value ?? null;
  }, HERO_NAME);
}

test.describe("TASK-63 texture profiles (metadata + sampler-only, original conserved)", () => {
  test("pixel-art/illustration sampling, stale + missing-derived detection, reload persistence", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    const pageErrors: string[] = [];
    const profileWarnings: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    page.on("console", (msg) => {
      const text = msg.text();
      if (text.includes("texture profile not applied"))
        profileWarnings.push(text);
    });

    const pngV1 = makeHeroPng(false);
    const expectedFingerprintV1 = createHash("sha256")
      .update(pngV1)
      .digest("hex");

    await bootToEditor(page);

    // 1) Import v1 bytes into the existing asset store.
    await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      await (window as any).__editorTest__.import_asset_file(
        "t63-hero.png",
        "image/png",
        bytes,
      );
    }, pngV1.toString("base64"));

    // 2) Seed the scene: one scaled sprite entity referencing the original.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t63-scene",
        name: "t63-scene",
        entities: [
          {
            id: ENTITY_ID,
            name: "T63Hero",
            components: [
              { type_id: "editor.Name", values: { name: "T63Hero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: 0 },
                  rotation: 0,
                  scale: { x: SCALE, y: SCALE },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: HERO_NAME,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );
    // Baseline: image visible (left dark / right bright), no profile yet.
    const baseline = await waitForScanline(
      page,
      (p) => p.leftMean < 80 && p.rightMean > 175,
      "baseline-rendered",
    );
    log63("baseline", { ...baseline });
    expect(baseline.leftMean, "baseline left half dark").toBeLessThan(80);
    expect(baseline.rightMean, "baseline right half bright").toBeGreaterThan(
      175,
    );
    expect(
      await heroDiagnostic(page),
      "no profile diagnostic before any profile is applied",
    ).toBeUndefined();
    expect(await getProfile(page), "no profile metadata initially").toBeNull();

    // Debug isolation: bridge-direct set/get round-trip (same WASM entry
    // points the UI control calls), then clear before the UI steps.
    const directProbe = await page.evaluate(async () => {
      const setRaw = await (window as any).__editorTest__.set_texture_profile(
        "t63-hero.png",
        "pixel_art",
        "",
      );
      const setParsed =
        typeof setRaw === "string" ? JSON.parse(setRaw) : setRaw;
      const getRaw = await (window as any).__editorTest__.get_texture_profile("t63-hero.png");
      const getParsed =
        typeof getRaw === "string" ? JSON.parse(getRaw) : getRaw;
      await (window as any).__editorTest__.set_texture_profile("t63-hero.png", "", "");
      (window as any).__editorTest__.hot_reload_asset_wasm("t63-hero.png");
      return { setParsed, getParsed };
    });
    log63("bridge-direct", {
      setOk: directProbe.setParsed?.ok,
      setValue: directProbe.setParsed?.value ?? null,
      getValue: directProbe.getParsed?.value ?? null,
    });
    // 3) Apply pixel-art through the Inspector authoring control.
    //    The row click carries an explicit timeout: with no action
    //    timeout Playwright's stability wait starved for ~870s under
    //    continuous inspector pushes after the hot reload above
    //    (probed in TASK-63), burning the whole test budget. A forced
    //    retry still dispatches the real click sequence to the row.
    const heroRow = page.locator(
      `[data-testid="hierarchy-entity-${ENTITY_ID}"]`,
    );
    await expect(heroRow).toBeVisible({ timeout: 30_000 });
    try {
      await heroRow.click({ timeout: 30_000 });
    } catch {
      log63("hierarchy-force-click", {});
      await heroRow.click({ timeout: 30_000, force: true });
    }
    await applyProfileViaUi(page, "pixel_art");
    await expect(
      page.locator('[data-testid="texture-profile-status"]'),
    ).toHaveText(/pixel_art/, { timeout: 30_000 });

    const pixelArtDiag = await waitForHeroDiagnostic(
      page,
      (d) => d.applied === true && d.filter === "nearest",
      "pixel-art-applied",
    );
    expect(pixelArtDiag.profile).toBe("pixel_art");
    expect(pixelArtDiag.profile_version).toBe(1);
    expect(pixelArtDiag.reason).toBe("");

    // AC1: metadata recorded in the sidecar, fingerprint of exact bytes.
    const metaPixelArt = await getProfile(page);
    log63("metadata-pixel-art", { meta: metaPixelArt });
    expect(metaPixelArt?.source).toBe(HERO_NAME);
    expect(metaPixelArt?.fingerprint).toBe(expectedFingerprintV1);
    expect(metaPixelArt?.profile).toBe("pixel_art");
    expect(metaPixelArt?.profile_version).toBe(1);
    expect(metaPixelArt?.derived ?? undefined).toBeUndefined();

    // AC2 pixel evidence: hard edge under nearest sampling. Poll the
    // pixels: the diagnostic above proves the Rust sampler state, not
    // that the canvas frame already shows it.
    const nearestScan = await waitForScanline(
      page,
      (p) => p.leftMean < 80 && p.rightMean > 175 && p.edgeGrays === 0,
      "nearest-hard-edge",
    );
    log63("scan-nearest", { ...nearestScan });
    expect(nearestScan.leftMean).toBeLessThan(80);
    expect(nearestScan.rightMean).toBeGreaterThan(175);
    expect(
      nearestScan.edgeGrays,
      "nearest sampling keeps a hard texel edge (no blended texels)",
    ).toBe(0);

    // 4) Switch to illustration via the same control: linear sampling.
    await applyProfileViaUi(page, "illustration");
    await expect(
      page.locator('[data-testid="texture-profile-status"]'),
    ).toHaveText(/illustration/, { timeout: 30_000 });
    const linearDiag = await waitForHeroDiagnostic(
      page,
      (d) => d.applied === true && d.filter === "linear",
      "illustration-applied",
    );
    expect(linearDiag.profile).toBe("illustration");

    // Same frame-lag race in mirror: poll until the blended edge is
    // actually on screen (criteria unchanged).
    const linearScan = await waitForScanline(
      page,
      (p) => p.leftMean < 80 && p.rightMean > 175 && p.edgeGrays > 0,
      "linear-blended-edge",
    );
    log63("scan-linear", { ...linearScan });
    expect(linearScan.leftMean).toBeLessThan(80);
    expect(linearScan.rightMean).toBeGreaterThan(175);
    expect(
      linearScan.edgeGrays,
      "linear sampling blends texels at the edge",
    ).toBeGreaterThan(0);

    // Scene still references the original asset (AC2).
    const snapshotBeforeReload = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const spriteBefore = (snapshotBeforeReload?.entities ?? [])
      .find((e: any) => e.id === ENTITY_ID)
      ?.components?.find((c: any) => c.type_id === "editor.Sprite2D");
    expect(spriteBefore?.values?.asset).toBe(HERO_NAME);

    // 5) AC4: save + full reload preserves metadata and applied sampling.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t63-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene === "function" &&
        typeof (window as any).__editorTest__.get_texture_profile === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t63-scene");
    });
    await expect
      .poll(
        async () => {
          const meta = await getProfile(page);
          return (
            meta?.profile === "illustration" &&
            meta?.fingerprint === expectedFingerprintV1
          );
        },
        {
          timeout: 30_000,
          intervals: [500],
          message: "texture profile metadata after reload",
        },
      )
      .toBe(true);

    const metaAfterReload = await getProfile(page);
    log63("metadata-after-reload", { meta: metaAfterReload });
    expect(metaAfterReload?.source).toBe(HERO_NAME);
    expect(metaAfterReload?.fingerprint).toBe(expectedFingerprintV1);
    expect(metaAfterReload?.profile).toBe("illustration");
    expect(metaAfterReload?.profile_version).toBe(1);

    const reloadDiag = await waitForHeroDiagnostic(
      page,
      (d) => d.applied === true && d.filter === "linear",
      "after-reload-applied",
    );
    expect(reloadDiag.profile).toBe("illustration");

    // 6) AC3: referenced derived missing → detected, original still shown.
    //    (Bridge-direct set + the same hot-reload the JS service emits.)
    await page.evaluate(async () => {
      await (window as any).__editorTest__.set_texture_profile(
        "t63-hero.png",
        "pixel_art",
        "t63-missing-derived.png",
      );
      (window as any).__editorTest__.hot_reload_asset_wasm("t63-hero.png");
    });
    const missingDiag = await waitForHeroDiagnostic(
      page,
      (d) => d.applied === false && d.reason === "derived_missing",
      "derived-missing",
    );
    expect(missingDiag.filter).toBe("default");
    const missingScan = await waitForScanline(
      page,
      (p) => p.leftMean < 80 && p.rightMean > 175,
      "derived-missing-original-shown",
    );
    log63("scan-derived-missing", { ...missingScan });
    expect(missingScan.leftMean).toBeLessThan(80);
    expect(missingScan.rightMean).toBeGreaterThan(175);

    // 7) Re-apply clean pixel-art, then replace the source bytes (v2).
    await page.evaluate(async () => {
      await (window as any).__editorTest__.set_texture_profile(
        "t63-hero.png",
        "pixel_art",
        "",
      );
      (window as any).__editorTest__.hot_reload_asset_wasm("t63-hero.png");
    });
    await waitForHeroDiagnostic(
      page,
      (d) => d.applied === true && d.filter === "nearest",
      "pixel-art-reapplied",
    );

    const pngV2 = makeHeroPng(true);
    await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      await (window as any).__editorTest__.import_asset_file(
        "t63-hero.png",
        "image/png",
        bytes,
      );
      // Same invalidation the JS asset service emits after a save.
      (window as any).__editorTest__.hot_reload_asset_wasm("t63-hero.png");
    }, pngV2.toString("base64"));

    const staleDiag = await waitForHeroDiagnostic(
      page,
      (d) => d.applied === false && d.reason === "source_changed",
      "source-changed",
    );
    expect(staleDiag.filter).toBe("default");
    expect(staleDiag.profile).toBe("pixel_art");

    // Original (v2 bytes) still shown: halves inverted vs v1, no fallback.
    const staleScan = await waitForScanline(
      page,
      (p) => p.leftMean > 175 && p.rightMean < 80,
      "source-changed-v2-shown",
    );
    log63("scan-source-changed", { ...staleScan });
    expect(staleScan.leftMean, "v2 left half bright").toBeGreaterThan(175);
    expect(staleScan.rightMean, "v2 right half dark").toBeLessThan(80);

    // Scene reference intact after every detection path (AC2/AC3).
    const snapshotFinal = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const spriteFinal = (snapshotFinal?.entities ?? [])
      .find((e: any) => e.id === ENTITY_ID)
      ?.components?.find((c: any) => c.type_id === "editor.Sprite2D");
    log63("final-snapshot", { asset: spriteFinal?.values?.asset });
    expect(spriteFinal?.values?.asset).toBe(HERO_NAME);

    // Detection was loud, never silent; and nothing crashed.
    log63("warnings", { count: profileWarnings.length });
    expect(
      profileWarnings.some((w) => w.includes(HERO_NAME)),
      "stale/missing profile warns on console",
    ).toBe(true);
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
