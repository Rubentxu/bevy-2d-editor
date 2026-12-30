import { test, expect, type Page } from "@playwright/test";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task788-play-tick-inspection (TASK-788) — inspect one tick of
 * Play without contaminating the authoring scene.
 *
 * AC1: enter Play, pause, advance one tick at a time and inspect
 * actor/camera/input/resources in the banner readout (backed by
 * the per-tick snapshot the preview world publishes). Stop
 * restores selection, zoom and the authoring history.
 * AC2: the stepped tape rises once for a short jump and lands;
 * after a window blur no input repeats. (Tick-exact digest
 * parity headless vs stepped preview is pinned in Rust:
 * replay_preview_differential::
 * short_jump_tape_coincides_…; the engine-side focus-loss key
 * release is pinned by the TASK-630 screen_focus_loss tests.)
 * AC3: after Stop the authored document is preserved (field
 * value), the pending-delta count reads 0 (real-count discard is
 * pinned in Rust: discard_runtime_deltas…), and a second Play
 * run starts at the authored spawn with a fresh tick/score and
 * no activation events from the first run.
 *
 * Seeding drives the bridge test seam (setup only); every Play
 * action is the real user path (play-btn, banner buttons,
 * keyboard, canvas focus). Bridge reads are observation only.
 *
 * Config: playwright.task788.config.ts (port 53788).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t788-hero";
const SCREENSHOT_PATH = join(
  process.env.TMPDIR ?? "/tmp",
  "task788-play-tick.png",
);

interface TickSnap {
  phase: string;
  paused: boolean;
  tick: number;
  actor: { name: string; x: number; y: number; grounded: boolean | null } | null;
  camera: { x: number; y: number } | null;
  input: { left: boolean; right: boolean; jump: boolean; jump_edge_pending: boolean };
  resources: { score: number; total_pickups: number; outcome: string };
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.get_play_tick_inspection_wasm ===
        "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function tickSnap(page: Page): Promise<TickSnap | null> {
  const raw = await page.evaluate(() => {
    const fn = (window as any).__editorTest__.get_play_tick_inspection_wasm;
    const v = typeof fn === "function" ? fn() : null;
    return typeof v === "string" ? v : v === null ? "null" : JSON.stringify(v);
  });
  if (raw === "null") return null;
  return JSON.parse(raw) as TickSnap;
}

async function seedHero(page: Page): Promise<void> {
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task788-play-tick",
        name: "Task788 Play Tick",
        entities: [
          {
            id: entityId,
            name: "Player",
            components: [
              { type_id: "editor.Name", values: { name: "Player" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 10, y: -200 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "game.PlayerController",
                values: { speed: 200, jump_force: 400 },
              },
              { type_id: "game.PlatformProfile", values: {} },
              {
                type_id: "game.PlatformCollider",
                values: { half_width: 24, half_height: 24 },
              },
            ],
          },
          {
            id: "t788-floor",
            name: "Floor",
            components: [
              { type_id: "editor.Name", values: { name: "Floor" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: -244 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "game.PlatformCollider",
                values: { half_width: 448, half_height: 20 },
              },
            ],
          },
          {
            id: "t788-pickup",
            name: "Pickup",
            components: [
              { type_id: "editor.Name", values: { name: "Pickup" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 300, y: -200 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      }),
    );
  }, ENTITY_ID);
  const row = page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`);
  await expect(row).toBeVisible({ timeout: 10_000 });
  await row.click();
  await expect(row).toHaveAttribute("aria-selected", "true");
}

async function focusCanvas(page: Page): Promise<void> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  }
}

/** Click Step tick until `pred` holds on the published snapshot. */
async function stepUntil(
  page: Page,
  pred: (s: TickSnap) => boolean,
  what: string,
  maxClicks = 400,
): Promise<TickSnap> {
  const step = page.locator('[data-testid="play-preview-step"]');
  for (let i = 0; i < maxClicks; i++) {
    const s = await tickSnap(page);
    if (s && pred(s)) return s;
    await step.click();
    await page.waitForTimeout(50);
  }
  const last = await tickSnap(page);
  throw new Error(`stepUntil(${what}) exhausted ${maxClicks} clicks; last=${JSON.stringify(last)}`);
}

test.describe("TASK-788 play tick inspection", () => {
  test("pause/step/inspect in Play, stop restores authoring state, second run clean", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await seedHero(page);

    // Zoom in twice in Edit (the status-bar zoom dropdown sits
    // under the right dock at this viewport); Play/Stop must
    // restore whatever percentage was set (AC1).
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    const zoomText = (
      (await page.locator('[data-testid="status-segment-zoom"]').textContent()) ?? ""
    ).trim();
    expect(zoomText, "zoom moved off 100%").toContain("%");
    expect(zoomText).not.toBe("100%");

    // One authoring edit (x: 10 -> 40) so history has an entry
    // that must survive the Play round-trip (AC1).
    const xField = page.locator('[data-testid="field-translation-x"]');
    await expect(xField).toBeVisible({ timeout: 10_000 });
    await expect(xField).toHaveValue("10");
    await xField.fill("40");
    await page.keyboard.press("Enter");
    await expect(xField).toHaveValue("40", { timeout: 10_000 });
    await expect(page.locator('[data-testid="undo-btn"]')).toBeEnabled({
      timeout: 10_000,
    });

    // Enter Play through the real menubar Play button.
    await page.locator('[data-testid="play-btn"]').click();
    const banner = page.locator('[data-testid="play-preview-banner"]');
    await expect(banner).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="play-preview-tick"]'),
    ).toContainText(/Tick \d/, { timeout: 15_000 });
    await page.screenshot({ path: SCREENSHOT_PATH });
    // eslint-disable-next-line no-console
    console.log(`TASK788[screenshot] ${SCREENSHOT_PATH}`);

    // Pause from the banner; the tick must freeze (AC1).
    await page.locator('[data-testid="play-preview-pause"]').click();
    await expect
      .poll(async () => (await tickSnap(page))?.paused, {
        timeout: 10_000,
        message: "banner Pause pauses the attempt",
      })
      .toBe(true);
    const frozen = await tickSnap(page);
    await page.waitForTimeout(700);
    const stillFrozen = await tickSnap(page);
    expect(stillFrozen?.tick, "paused: tick frozen").toBe(frozen?.tick);

    // Inspection surface: actor/camera/input/resources present.
    expect(frozen?.actor?.name, "actor inspected").toBe("Player");
    expect(frozen?.camera, "camera inspected").not.toBeNull();
    expect(frozen?.resources.total_pickups, "resources inspected").toBe(1);
    expect(frozen?.resources.score, "fresh score").toBe(0);
    await expect(
      page.locator('[data-testid="play-preview-resources"]'),
    ).toContainText("0/1");

    // Hold RIGHT (canvas focus first, like a player), then step:
    // exactly one tick per effective step, actor advances (AC1/2).
    await focusCanvas(page);
    await page.keyboard.down("ArrowRight");
    await expect
      .poll(async () => (await tickSnap(page))?.input.right, {
        timeout: 10_000,
        message: "held RIGHT reaches the snapshot",
      })
      .toBe(true);
    const beforeStep = await tickSnap(page);
    const stepped1 = await stepUntil(
      page,
      (s) => s.tick > (beforeStep?.tick ?? 0),
      "first stepped tick",
    );
    expect(
      stepped1.tick - (beforeStep?.tick ?? 0),
      "one effective step = exactly one tick",
    ).toBe(1);
    await page.keyboard.up("ArrowRight");

    // Short jump: resume, tap Space once, pause again, then step
    // tick-by-tick through rise and landing (AC2).
    await page.locator('[data-testid="play-preview-pause"]').click();
    await expect
      .poll(async () => (await tickSnap(page))?.paused, { timeout: 10_000 })
      .toBe(false);
    const ground = await tickSnap(page);
    const groundY = ground?.actor?.y ?? 0;
    await focusCanvas(page);
    // Space must land on the canvas, not on the still-focused
    // Resume button (button activation would eat the tap while
    // paused, where capture correctly drops it).
    await page.evaluate(() => {
      (document.activeElement as HTMLElement | null)?.blur?.();
      document
        .getElementById("bevy-canvas")
        ?.focus({ preventScroll: true });
    });
    await page.keyboard.down("Space");
    await expect
      .poll(async () => (await tickSnap(page))?.input.jump, {
        timeout: 10_000,
        message: "Space press reaches the engine input snapshot",
      })
      .toBe(true);
    await page.keyboard.up("Space");
    // Poll the live arc while resumed, then pause mid-air: the
    // resume window is long enough for the whole jump to land
    // unseen if we pause only after a fixed delay.
    let apexY = groundY;
    await expect
      .poll(
        async () => {
          const s = await tickSnap(page);
          apexY = Math.max(apexY, s?.actor?.y ?? groundY);
          return (s?.actor?.y ?? 0) > groundY + 20;
        },
        { timeout: 10_000, message: "jump rises while resumed" },
      )
      .toBe(true);
    await page.locator('[data-testid="play-preview-pause"]').click();
    await expect
      .poll(async () => (await tickSnap(page))?.paused, { timeout: 10_000 })
      .toBe(true);

    const airborne = await tickSnap(page);
    const landed = await stepUntil(
      page,
      (s) => s.actor?.grounded === true && Math.abs((s.actor?.y ?? 0) - groundY) <= 2,
      "landing",
    );
    expect(apexY, "jump rose above ground before landing").toBeGreaterThan(
      groundY + 20,
    );
    expect(
      (airborne?.actor?.y ?? 0) > groundY,
      "paused mid-air above ground",
    ).toBe(true);
    const firstRunFinalTick = landed.tick;

    // Focus change must not repeat input: blur the window, then
    // step — no second jump, actor stays grounded (AC2).
    await page.evaluate(() => {
      window.dispatchEvent(new Event("blur"));
      (document.activeElement as HTMLElement | null)?.blur?.();
    });
    const afterBlur = await stepUntil(
      page,
      (s) => s.tick >= landed.tick + 3,
      "three ticks after blur",
    );
    expect(
      Math.abs((afterBlur.actor?.y ?? 0) - groundY),
      "no repeated jump after focus loss",
    ).toBeLessThanOrEqual(2);
    expect(afterBlur.input.jump, "no jump input after focus loss").toBe(false);

    // Stop via the banner: authoring state restored (AC1).
    await page.locator('[data-testid="play-preview-exit"]').click();
    await expect(banner).toHaveCount(0);
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene");
    const row = page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`);
    await expect(row).toBeVisible({ timeout: 10_000 });
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(xField).toHaveValue("40", {
      timeout: 10_000,
      message: "document preserved: runtime motion never wrote the authored x",
    });
    await expect(
      page.locator('[data-testid="status-segment-zoom"]'),
    ).toContainText(zoomText);

    // AC3: pending runtime changes read 0 in this flat scene and
    // the document above is untouched either way (the discard
    // mechanics with real deltas are pinned in Rust).
    await expect
      .poll(
        async () =>
          await page.locator('[data-testid="rpi-delta-count"]').textContent(),
        { timeout: 15_000, message: "runtime-changes count settles" },
      )
      .toBe("0");
    await expect(xField).toHaveValue("40");

    // History survived Play: undo reverts the pre-Play edit.
    await expect(page.locator('[data-testid="undo-btn"]')).toBeEnabled({
      timeout: 10_000,
    });
    await page.locator('[data-testid="undo-btn"]').click();
    await expect(xField).toHaveValue("10", { timeout: 10_000 });

    // Second run starts clean (AC3): fresh tick near zero, actor
    // at the (undone) authored spawn, score 0, no stale events.
    await page.locator('[data-testid="play-btn"]').click();
    await expect(banner).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="play-preview-pause"]').click();
    await expect
      .poll(async () => (await tickSnap(page))?.paused, { timeout: 10_000 })
      .toBe(true);
    const second = await tickSnap(page);
    expect(second?.tick ?? Infinity, "second run tick restarts").toBeLessThan(
      firstRunFinalTick,
    );
    expect(Math.abs((second?.actor?.x ?? Infinity) - 10), "second run at authored spawn").toBeLessThanOrEqual(2);
    expect(second?.resources.score, "second run score fresh").toBe(0);
    expect(second?.attempt, "second run is a later attempt").toBeGreaterThan(1);

    await page.locator('[data-testid="play-preview-exit"]').click();
    await expect(banner).toHaveCount(0);
    await expect(
      page.locator('[data-testid="rpi-activation-events"] li'),
    ).toHaveCount(0, { timeout: 15_000 });
  });
});
