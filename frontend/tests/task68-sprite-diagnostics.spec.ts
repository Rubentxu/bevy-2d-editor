import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot } from "./helpers/canonical-ui";

/**
 * task68-sprite-diagnostics (TASK-68) — Sprite2D image / material /
 * texture-profile diagnostics visible in the GUI.
 *
 * Seeded scene (bridge-direct, TASK-57/63/65 pattern; every assertion
 * below drives or reads the real GUI):
 *   - `t68-ghost` with Sprite2D.asset = t68-ghost.png (never imported)
 *     and material_preset Flash -> magenta fallback + unapplied preset.
 *   - `t68-hero` with Sprite2D.asset = t68-hero.png (imported bytes).
 *   - `t68-unsupported` with preset Sparkle on the hero image.
 *
 * Journey: select the ghost -> the card status line names the image and
 * material diagnostics from the bridge getters; ProblemsTab mirrors
 * them; fixing the asset through the real picker clears the card line
 * without a reload; applying a texture profile names `applied`, then
 * bridge-seeded `derived_missing` and `source_changed` states name
 * their reason tokens as visible text (task63 seeding pattern).
 *
 * Config: playwright.task68.config.ts (port 5245).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t68-hero.png";
const GHOST_NAME = "t68-ghost.png";
const DERIVED_NAME = "t68-missing-derived.png";
const IMG = 32;

const T0 = Date.now();
function log68(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK68[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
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

/** 32x32 RGBA PNG. v1: left black / right white. v2: inverted (task63). */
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
      typeof (window as any).__editorTest__.get_sprite_image_diagnostics === "function" &&
      typeof (window as any).__editorTest__.get_sprite_material_diagnostics === "function" &&
      typeof (window as any).__editorTest__.get_texture_profile_diagnostics === "function" &&
      typeof (window as any).__editorTest__.set_texture_profile === "function" &&
      typeof (window as any).__editorTest__.hot_reload_asset_wasm === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

function spriteEntity(
  id: string,
  name: string,
  pos: { x: number; y: number },
  extraValues: Record<string, unknown> = {},
) {
  return {
    id,
    name,
    components: [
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
          asset: HERO_NAME,
          color: { r: 1, g: 1, b: 1, a: 1 },
          anchor: "Center",
          ...extraValues,
        },
      },
    ],
  };
}

async function spriteAssetOf(page: Page, entityId: string): Promise<string> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  const sprite = (ent?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  );
  return sprite?.values?.asset ?? "";
}

async function selectEntityRow(page: Page, entityId: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  try {
    await row.click({ timeout: 30_000 });
  } catch {
    log68("hierarchy-force-click", { entityId });
    await row.click({ timeout: 30_000, force: true });
  }
}

/** Apply a texture profile through the Inspector select (task63 pattern:
 * native setter + input/change, re-issued while polling because an
 * inspector refresh can replace the select node mid-gesture). */
async function applyProfileViaUi(
  page: Page,
  target: "pixel_art" | "illustration",
): Promise<void> {
  const select = page.locator('[data-testid="texture-profile-select"]');
  await expect(select).toBeVisible({ timeout: 30_000 });
  await expect(select).toBeEnabled({ timeout: 30_000 });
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
    status = read.status;
    if (status !== null && status.startsWith(target)) break;
    await page.waitForTimeout(500);
  }
  log68("ui-apply-profile", { target, status });
}

async function openProblemsTab(page: Page) {
  const tab = page.locator('[data-testid="bottom-dock-tab-problems"]');
  await expect(tab).toBeVisible({ timeout: 30_000 });
  await tab.click({ timeout: 30_000 });
  const panel = page.locator('[data-testid="bottom-tabpanel-problems"]');
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

test.describe("TASK-68 sprite diagnostics visible in the GUI", () => {
  test("card status line names image/material/texture diagnostics and clears on fix without reload", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // 1) Import the hero bytes (seeding; authoring below is via GUI).
    await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      await (window as any).__editorTest__.import_asset_file(
        "t68-hero.png",
        "image/png",
        bytes,
      );
    }, makeHeroPng(false).toString("base64"));

    // 2) Seed: ghost (missing image + Flash), hero, unsupported preset.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t68-scene",
        name: "t68-scene",
        entities: [
          spriteEntity(
            "t68-ghost",
            "GhostHero",
            { x: 0, y: -150 },
            {
              asset: GHOST_NAME,
              material_preset: "Flash",
            },
          ),
          spriteEntity("t68-hero", "Hero", { x: -170, y: 80 }),
          spriteEntity(
            "t68-unsupported",
            "UnsupportedHero",
            { x: 260, y: -170 },
            { material_preset: "Sparkle" },
          ),
        ],
      },
    );
    await page.waitForTimeout(2500);

    // Bridge truth behind the GUI lines (exact shapes from preview_runtime).
    const imageDiags = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const materialDiags = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_sprite_material_diagnostics();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    log68("bridge-diagnostics", { imageDiags, materialDiags });
    expect(
      imageDiags.some((d: any) => d.asset === GHOST_NAME && d.error),
      "ghost produces an image diagnostic with error text",
    ).toBe(true);
    expect(
      materialDiags.some(
        (d: any) => d.entity?.includes("t68-ghost") && d.preset === "Flash",
      ),
      "ghost Flash produces a material diagnostic",
    ).toBe(true);

    // 3) AC1: ghost card status line names image + preset diagnostics.
    await selectEntityRow(page, "t68-ghost");
    const statusLine = page.locator('[data-testid="sprite-diagnostic-status"]');
    await expect(statusLine).toBeVisible({ timeout: 30_000 });
    await expect(statusLine).toContainText(GHOST_NAME);
    await expect(statusLine).toContainText(/magenta/);
    await expect(statusLine).toContainText(/Flash/);
    await expect(statusLine).toContainText(/not applied/);
    log68("ghost-status-line", {
      text: (await statusLine.textContent()) ?? "",
    });
    // The TASK-65 card-local warning coexists (untouched surface).
    await expect(
      page.locator('[data-testid="sprite-asset-diagnostic"]'),
    ).toBeVisible({ timeout: 15_000 });

    // 4) AC3: ProblemsTab mirrors both diagnostics as issues.
    const problemsPanel = await openProblemsTab(page);
    await expect(problemsPanel).toContainText("sprite_image_not_found", {
      timeout: 30_000,
    });
    await expect(problemsPanel).toContainText(GHOST_NAME);
    await expect(problemsPanel).toContainText("sprite_material_not_applied");
    log68("problems-mirror", {
      text: (await problemsPanel.textContent()) ?? "",
    });

    // 5) AC4: fix through the real picker; the warning clears in place.
    await selectEntityRow(page, "t68-ghost");
    const picker = page.locator('[data-testid="sprite-asset-picker"]');
    await expect(picker).toBeVisible({ timeout: 30_000 });
    await picker.selectOption(HERO_NAME);
    await expect
      .poll(async () => spriteAssetOf(page, "t68-ghost"), {
        timeout: 15_000,
        message: "picker selection commits the fixed asset",
      })
      .toBe(HERO_NAME);
    await expect(statusLine).toHaveCount(0, { timeout: 30_000 });
    await expect(
      page.locator('[data-testid="sprite-asset-diagnostic"]'),
    ).toHaveCount(0, { timeout: 30_000 });
    log68("ghost-fixed", { asset: await spriteAssetOf(page, "t68-ghost") });

    // 6) AC1/AC2: healthy hero — apply pixel_art via the real select; the
    //    texture diagnostic names the applied profile as visible text.
    await selectEntityRow(page, "t68-hero");
    await applyProfileViaUi(page, "pixel_art");
    const textureLine = page.locator(
      '[data-testid="texture-profile-diagnostic"]',
    );
    await expect(textureLine).toBeVisible({ timeout: 30_000 });
    await expect(textureLine).toContainText(/pixel_art/);
    await expect(textureLine).toContainText(/applied/);
    await expect(statusLine).toBeVisible({ timeout: 30_000 });
    await expect(statusLine).toContainText(/applied \(nearest\)/);
    log68("texture-applied", {
      text: (await textureLine.textContent()) ?? "",
    });

    // 7) AC2: derived_missing named as accessible text (bridge-seeded
    //    state per task63; the assertion reads the GUI line).
    await page.evaluate(async () => {
      await (window as any).__editorTest__.set_texture_profile(
        "t68-hero.png",
        "pixel_art",
        "t68-missing-derived.png",
      );
      (window as any).__editorTest__.hot_reload_asset_wasm("t68-hero.png");
    });
    await expect(textureLine).toContainText("derived_missing", {
      timeout: 30_000,
    });
    await expect(statusLine).toContainText("derived_missing", {
      timeout: 30_000,
    });
    log68("texture-derived-missing", {
      text: (await textureLine.textContent()) ?? "",
    });

    // 8) AC2: source_changed named as accessible text after byte swap.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.set_texture_profile(
        "t68-hero.png",
        "pixel_art",
        "",
      );
      (window as any).__editorTest__.hot_reload_asset_wasm("t68-hero.png");
    });
    await expect(textureLine).toContainText(/applied \(nearest\)/, {
      timeout: 30_000,
    });
    await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      await (window as any).__editorTest__.import_asset_file(
        "t68-hero.png",
        "image/png",
        bytes,
      );
      (window as any).__editorTest__.hot_reload_asset_wasm("t68-hero.png");
    }, makeHeroPng(true).toString("base64"));
    await expect(textureLine).toContainText("source_changed", {
      timeout: 30_000,
    });
    await expect(statusLine).toContainText("source_changed", {
      timeout: 30_000,
    });
    log68("texture-source-changed", {
      text: (await textureLine.textContent()) ?? "",
    });

    // ProblemsTab also names the degraded profile.
    const panelAgain = page.locator('[data-testid="bottom-tabpanel-problems"]');
    if (await panelAgain.isVisible().catch(() => false)) {
      await expect(panelAgain).toContainText("texture_profile_source_changed", {
        timeout: 30_000,
      });
    }

    // 9) Unsupported preset: existing local line + bridge status line.
    await selectEntityRow(page, "t68-unsupported");
    await expect(
      page.locator('[data-testid="material-preset-diagnostic"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(statusLine).toBeVisible({ timeout: 30_000 });
    await expect(statusLine).toContainText(/Sparkle/);
    log68("unsupported-status-line", {
      text: (await statusLine.textContent()) ?? "",
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
    log68("done", {});
  });
});
