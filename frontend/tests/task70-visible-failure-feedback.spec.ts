import { test, expect, type Page, type Locator } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task70-visible-failure-feedback (TASK-70) — failed operations must be
 * visible to the user, not console-only.
 *
 * Surfaces and real failure provokations (no console asserts):
 * - Scene assets (ProjectAssetBrowser): rename to an existing logical path
 *   (backend "Duplicate logical path"), place-instance of a freshly created
 *   empty asset (backend "Empty asset: cannot place instance..."), duplicate with
 *   a stubbed bridge rejection (a missing-asset state cannot be reached by
 *   clicking faster than the 500ms catalog poll without racing it), and
 *   delete confirmed after the asset was removed through the bridge
 *   (backend "Asset not found"). All four must surface an error toast
 *   (role=status queue, data-testid=toast-error) carrying the reason.
 * - Logic graph (LogicGraphEditor): self-connect drag (done -> trigger on
 *   the same node) must show the role=alert banner (logic-graph-error).
 *   Connect/add failures already route to that banner since TASK-67.
 * - Animation clip Play/Stop (AnimationClipSection): Play with a no-op
 *   stubbed bridge (the intent never takes effect) must report
 *   "Play failed" in clip-status after the confirmation poll; the restored
 *   real Play/Stop must confirm "playing"/"stopped" in the same line and
 *   in `get_animation_state`.
 * - Rust export copy (ExportRustModal, copy handler only): a clipboard
 *   writeText that rejects (denied permission) must show "Copy failed"
 *   with the reason; a successful copy confirms "Copied to clipboard.".
 *
 * Config: playwright.task70.config.ts (port 5247).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log70(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK70[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page, bridgeFns: string[]): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    (fns: string[]) =>
      fns.every((n) => typeof (window as any).__editorTest__?.[n] === "function"),
    bridgeFns,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForFunction(
    () => document.readyState === "complete",
    undefined,
    {
      timeout: WASM_LOAD_TIMEOUT,
    },
  );
}

/** First error toast whose text contains `text` (stack may hold several). */
function errorToast(page: Page, text: string): Locator {
  return page
    .locator('[data-testid="toast-error"]')
    .filter({ hasText: text })
    .first();
}

async function expectErrorToast(page: Page, text: string): Promise<void> {
  await expect(errorToast(page, text)).toBeVisible({ timeout: 15_000 });
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

/** Assert real focus sits on the element named by `testId` (TASK-42 pattern). */
async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

/**
 * Fill the open prompt dialog and confirm, retrying while the same
 * dialog stays open: a re-render can reset the controlled input
 * between fill and click, which would submit an empty/wrong value.
 * Exits as soon as the dialog closes, i.e. once the submit observably
 * took effect (the caller then asserts the resulting toast/state).
 */
async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expectActive(page, "prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
  const error = page.locator('[data-testid="prompt-dialog-error"]');
  // Only (re)submit when the previous attempt observably did not
  // take effect: validation error shown, or the controlled input
  // lost the value to a re-render reset. While a submit is merely
  // in flight (dialog open, value intact, no error), wait: clicking
  // confirm again re-submits the same create, the duplicate rejects,
  // and the dialog wedges open (TASK-108 CI failure in task96).
  let submitted = false;
  await expect
    .poll(
      async () => {
        const currentTitle = await page
          .evaluate(
            () =>
              document.querySelector("#prompt-dialog-title")?.textContent ?? "",
          )
          .catch(() => "");
        if (currentTitle !== title) return true;
        const retry =
          !submitted ||
          (await error.isVisible().catch(() => false)) ||
          (await input.inputValue().catch(() => "")) !== value;
        if (!retry) return false;
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        // Only a click that actually landed counts as submitted: a
        // timeout here means the button was not actionable yet (the
        // controlled value had not flushed), so the next poll retries.
        const landed = await confirm
          .click({ timeout: 2_000 })
          .then(() => true)
          .catch(() => false);
        if (landed) submitted = true;
        return false;
      },
      // 120s (TASK-121 local-authority calibration): the create submit
      // round-trip through the dev WASM exceeded 30s, then 60s, under
      // machine contention from unrelated sealed PipelineK test runs
      // sharing this host (task96/task98 timeouts; both pass isolated).
      // The predicate still requires real dialog closure — no assertion
      // weakened.
      { timeout: 120_000 },
    )
    .toBe(true);
}

test.describe("TASK-70 visible failure feedback", () => {
  test("asset rename/place/duplicate/delete failures show error toasts with reasons", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, [
      "create_scene_asset",
      "get_scene_asset_catalog_json",
      "delete_scene_asset",
      "duplicate_scene_asset",
      "rename_scene_asset",
      "place_scene_instance",
    ]);

    // No load_project(): on a fresh OPFS it rejects ("project.json not
    // found"); create_scene_asset registers + persists each asset itself.
    await expect
      .poll(async () =>
        page.evaluate(() => {
          try {
            const raw = (window as any).__editorTest__.get_scene_asset_catalog_json();
            const catalog = typeof raw === "string" ? JSON.parse(raw) : raw;
            return Array.isArray(catalog);
          } catch {
            return false;
          }
        }),
      )
      .toBe(true);
    const created = await page.evaluate(async () => {
      const w = window as any;
      await (w as any).__editorTest__.create_scene_asset("t70alpha", "actor");
      await (w as any).__editorTest__.create_scene_asset("t70beta", "actor");
      const raw = await (w as any).__editorTest__.get_scene_asset_catalog_json();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const alpha = created.find((e: any) => e.logical_path.includes("t70alpha"));
    const beta = created.find((e: any) => e.logical_path.includes("t70beta"));
    expect(alpha, "alpha asset created").toBeTruthy();
    expect(beta, "beta asset created").toBeTruthy();
    log70("assets-created", { alpha, beta });

    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    const rowA = page.locator(`[data-testid="asset-row-${alpha.asset_id}"]`);
    await expect(rowA).toBeVisible({ timeout: 30_000 });

    // 1) Rename A onto B's logical path -> real backend duplicate rejection.
    await rowA.locator('[data-testid="asset-rename-btn"]').click();
    const renameInput = rowA.locator('[data-testid="rename-input"]');
    await expect(renameInput).toBeVisible({ timeout: 15_000 });
    await expect(renameInput).toBeFocused();
    await renameInput.fill(beta.logical_path);
    await expect(renameInput).toHaveValue(beta.logical_path);
    await page.keyboard.press("Enter");
    await expectErrorToast(page, "Rename failed");
    await expect(errorToast(page, "Rename failed")).toContainText(
      "Duplicate logical path",
    );
    log70("rename-toast-ok", {});

    // 2) Place A with a non-object translation -> real backend rejection.
    await rowA.locator('[data-testid="asset-place-btn"]').click();
    const placeInput = page.locator('[data-testid="prompt-dialog-input"]');
    await expect(placeInput).toBeVisible({ timeout: 15_000 });
    await submitPromptStep(page, "Place Instance", "[1,2]");
    await expectErrorToast(page, "Place instance failed");
    // The backend rejects before translation validation: a freshly
    // created asset has zero root entities ("Empty asset...").
    await expect(errorToast(page, "Place instance failed")).toContainText(
      "Empty asset",
    );
    log70("place-toast-ok", {});

    // 3) Duplicate with a stubbed bridge rejection (see header note).
    await page.evaluate(() => {
      const w = window as any;
      w.__t70OrigDuplicate = (w as any).__editorTest__.duplicate_scene_asset;
      (w as any).__editorTest__.duplicate_scene_asset = async () => {
        throw new Error("Asset not found: t70-missing (stubbed bridge)");
      };
    });
    await rowA.locator('[data-testid="asset-duplicate-btn"]').click();
    await expectErrorToast(page, "Duplicate failed");
    await expect(errorToast(page, "Duplicate failed")).toContainText(
      "Asset not found",
    );
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.duplicate_scene_asset = w.__t70OrigDuplicate;
    });
    log70("duplicate-toast-ok", {});

    // 4) Delete confirmed after bridge removal -> "Asset not found".
    const rowB = page.locator(`[data-testid="asset-row-${beta.asset_id}"]`);
    await rowB.locator('[data-testid="asset-delete-btn"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await expectActive(page, "confirm-dialog-cancel-btn");
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.delete_scene_asset(id),
      beta.asset_id,
    );
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expectErrorToast(page, "Delete failed");
    await expect(errorToast(page, "Delete failed")).toContainText(
      "Asset not found",
    );
    log70("delete-toast-ok", {});
  });

  test("logic graph self-connect drag shows the visible error banner", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, ["get_logic_graph"]);

    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    const paletteItem = page.locator(
      '[data-testid="logic-palette-item-actuator.set_animation"]',
    );
    await paletteItem.waitFor({ state: "visible", timeout: 60_000 });
    await paletteItem.click();
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });

    const handleCenter = async (
      handleId: string,
    ): Promise<{ x: number; y: number }> => {
      const handle = page
        .locator(".react-flow__node")
        .first()
        .locator(`[data-handleid="${handleId}"]`);
      await handle.waitFor({ state: "visible", timeout: 15_000 });
      await handle.scrollIntoViewIfNeeded();
      // Layout settle: wait until the handle box stops moving.
      let prevBox = "";
      await expect
        .poll(
          async () => {
            const b = await handle.boundingBox();
            const key = b ? JSON.stringify(b) : "";
            const stable = key !== "" && key === prevBox;
            prevBox = key;
            return stable;
          },
          { timeout: 15_000 },
        )
        .toBe(true);
      const box = await handle.boundingBox();
      expect(box, `handle ${handleId} has a box`).toBeTruthy();
      return { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 };
    };

    const src = await handleCenter("done");
    const dst = await handleCenter("trigger");
    log70("self-drag", { src, dst });
    await page.mouse.move(src.x, src.y);
    await page.mouse.down();
    await page.mouse.move(dst.x, dst.y, { steps: 25 });
    // The connection line only renders while the drag is active; it is
    // an SVG path, so assert existence rather than Playwright visibility.
    await expect(page.locator(".react-flow__connection-path")).toHaveCount(1, {
      timeout: 15_000,
    });
    await page.mouse.up();

    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText("to itself", { timeout: 15_000 });
    await expect(page.locator(".react-flow__edge")).toHaveCount(0);
    log70("self-connect-banner-ok", {});
  });

  test("clip Play without effect reports failure; real Play/Stop confirm state", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, [
      "import_asset_file",
      "load_scene_json",
      "upsert_animation_clip",
      "set_sprite_animation_clip",
      "start_animation_clip",
      "stop_animation_clip",
      "get_animation_state",
      "get_animation_clips",
    ]);

    const atlasB64 = makeSolidPngBase64(64, 64, [255, 0, 0]);
    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(name, "image/png", bytes);
      },
      { b64: atlasB64, name: "t70-atlas.png" },
    );
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t70-scene",
        name: "t70-scene",
        entities: [
          {
            id: "t70-a",
            name: "ClipA",
            components: [
              { type_id: "editor.Name", values: { name: "ClipA" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: 80 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: "t70-atlas.png",
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t70-a"]'),
    ).toBeVisible({ timeout: 30_000 });

    await page.locator('[data-testid="hierarchy-entity-t70-a"]').click();
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    const clipField = (testId: string) =>
      page.locator(`[data-testid="${testId}"]`);
    await clipField("clip-name-input").fill("walk");
    await expect(clipField("clip-name-input")).toHaveValue("walk");
    await clipField("clip-tile-w-input").fill("64");
    await expect(clipField("clip-tile-w-input")).toHaveValue("64");
    await clipField("clip-tile-h-input").fill("64");
    await expect(clipField("clip-tile-h-input")).toHaveValue("64");
    await clipField("clip-columns-input").fill("1");
    await expect(clipField("clip-columns-input")).toHaveValue("1");
    await clipField("clip-spacing-input").fill("0");
    await expect(clipField("clip-spacing-input")).toHaveValue("0");
    await clipField("clip-frame-count-input").fill("2");
    await expect(clipField("clip-frame-count-input")).toHaveValue("2");
    await clipField("clip-duration-input").fill("4000");
    await expect(clipField("clip-duration-input")).toHaveValue("4000");
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" created and bound',
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="clip-play-btn"]')).toBeEnabled({
      timeout: 15_000,
    });

    // Play whose intent never takes effect (no-op bridge stub): the
    // section must report the failure instead of staying silent.
    await page.evaluate(() => {
      const w = window as any;
      w.__t70OrigStart = (w as any).__editorTest__.start_animation_clip;
      (w as any).__editorTest__.start_animation_clip = () => {};
    });
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "Play failed",
      { timeout: 25_000 },
    );
    log70("play-noop-failed-ok", {});

    // Real Play confirms in the section and in the live playback state.
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.start_animation_clip = w.__t70OrigStart;
    });
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" playing',
      { timeout: 15_000 },
    );
    await expect
      .poll(
        async () =>
          page.evaluate((id: string) => {
            const raw = (window as any).__editorTest__.get_animation_state(id);
            const s = typeof raw === "string" ? JSON.parse(raw) : raw;
            return s?.playing === true && s?.clip === "walk";
          }, "t70-a"),
        { timeout: 15_000 },
      )
      .toBe(true);

    // Real Stop confirms stopped in the section and removes live state.
    await page.locator('[data-testid="clip-stop-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" stopped',
      { timeout: 15_000 },
    );
    await expect
      .poll(
        async () =>
          page.evaluate((id: string) => {
            const raw = (window as any).__editorTest__.get_animation_state(id);
            const s = typeof raw === "string" ? JSON.parse(raw) : raw;
            return s?.clip ?? null;
          }, "t70-a"),
        { timeout: 15_000 },
      )
      .toBeNull();
    log70("play-stop-confirm-ok", {});
  });

  test("export copy confirms success and reports clipboard failure with reason", async ({
    page,
    context,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, ["export_code", "get_scene_snapshot"]);
    // NOTE (pre-existing at base, out of TASK-70 scope): export_code
    // returns a JS Map, so result.source is undefined and the modal
    // textarea stays empty; TASK-70 only owns the copy handler feedback.
    await context
      .grantPermissions(["clipboard-read", "clipboard-write"])
      .catch(() => undefined);
    // The first-run onboarding banner overlaps the modal buttons and
    // intercepts their clicks; dismiss it when present.
    await page
      .locator('[data-testid="onboarding-dismiss-btn"]')
      .click({ timeout: 5_000 })
      .catch(() => undefined);
    // The export action lives in the File menu (hidden until opened).
    await page
      .locator('[data-testid="menu-file"] .menu-trigger')
      .click({ timeout: 30_000 });
    await expect(page.locator('[data-testid="export-rs-btn"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.click('[data-testid="export-rs-btn"]');
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="export-rs-copy-btn"]'),
    ).toBeVisible({ timeout: 30_000 });
    // Pattern (d): focus must be inside the modal before clicking in it
    // (the export dialog frame itself receives initial focus).
    await expect(page.locator(".export-dialog")).toBeFocused();

    // Success path: probe the real clipboard first; if this headless
    // build denies it, stub a resolving writeText (handler proof only).
    const probe = await page.evaluate(async () => {
      try {
        await navigator.clipboard.writeText("t70-probe");
        return "real";
      } catch {
        return "denied";
      }
    });
    if (probe === "denied") {
      await page.evaluate(() => {
        Object.defineProperty(navigator, "clipboard", {
          value: { writeText: async () => undefined },
          configurable: true,
        });
      });
      log70("clipboard-probe-denied-stubbed-resolve", {});
    } else {
      log70("clipboard-probe-real-ok", {});
    }
    await page.locator('[data-testid="export-rs-copy-btn"]').click();
    await expect(
      page.locator('[data-testid="export-rs-copy-status"]'),
    ).toContainText("Copied to clipboard.", { timeout: 15_000 });

    // Failure path: denied clipboard write must show the reason.
    await page.evaluate(() => {
      Object.defineProperty(navigator, "clipboard", {
        value: {
          writeText: async () => {
            throw new Error("Clipboard write denied (simulated)");
          },
        },
        configurable: true,
      });
    });
    await page.locator('[data-testid="export-rs-copy-btn"]').click();
    await expect(
      page.locator('[data-testid="export-rs-copy-status"]'),
    ).toContainText("Copy failed", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="export-rs-copy-status"]'),
    ).toContainText("Clipboard write denied", { timeout: 15_000 });
    log70("copy-failure-status-ok", {});
  });
});

const CRC_TABLE_70 = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32_70(buf: Buffer): number {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++)
    c = CRC_TABLE_70[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk70(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32_70(body));
  return Buffer.concat([len, body, crc]);
}

/** Solid-color RGBA PNG (base64), Node-side like TASK-59's generator. */
function makeSolidPngBase64(
  w: number,
  h: number,
  rgb: [number, number, number],
): string {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc(h * (1 + w * 4));
  for (let y = 0; y < h; y++) {
    const rowStart = y * (1 + w * 4);
    raw[rowStart] = 0;
    for (let x = 0; x < w; x++) {
      const i = rowStart + 1 + x * 4;
      raw[i] = rgb[0];
      raw[i + 1] = rgb[1];
      raw[i + 2] = rgb[2];
      raw[i + 3] = 255;
    }
  }
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk70("IHDR", ihdr),
    pngChunk70("IDAT", deflateSync(raw)),
    pngChunk70("IEND", Buffer.alloc(0)),
  ]);
  return png.toString("base64");
}
