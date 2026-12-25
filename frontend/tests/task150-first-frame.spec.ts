import { test, expect, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-150 — correct first frame in Edit (no full-spritesheet flash, F-17).
 *
 * Journey, all through the GUI (no bridge seeding of the scene):
 *  1. Open the demo-plataformas example from the onboarding banner.
 *  2. As soon as the hierarchy reports the loaded demo, capture the
 *     FIRST presented canvas frame (two rAFs only — no settling poll
 *     that could hide a transient). Player/Coin/Goal bind looping
 *     clips over two-frame sheets (idle/spin/wave, clip_auto_play
 *     true); in Edit the first frame must already show each bound
 *     entity's FIRST CLIP FRAME only — never the whole sheet (which
 *     reads as two players / two coins / two flags side by side).
 *  3. Capture a SECOND frame 1.5 s later (stable Edit): it must be
 *     pixel-identical to the first (AC #1: first frame == stable
 *     state). The Edit poster is static — no playback state exists
 *     for the three bound entities (`get_animation_state` clip null),
 *     so the poster never advances in Edit.
 *  4. TASK-169: play each bound entity from its Inspector Animation
 *     section and press its Stop button there. After Stop, Edit must
 *     show the SAME single frame-0 poster again (pixel-identical to
 *     the stable frame) — never the restored whole sheet. Play-exit
 *     shares this no-state path (covered by the Rust gate tests); the
 *     GUI drives Stop because Play mode would also move the actors.
 *
 * Probes: element screenshot of the Bevy canvas decoded in-page
 * (TASK-57 pattern). World points assume canvas centre = origin and
 * 1 unit ≈ 1 CSS px (same assumption as task57/task59 specs):
 *  - inside-frame0 points are sprite-coloured in BOTH the sheet and
 *    the poster rendering (proves the sprite rendered at all);
 *  - sheet-only points sit inside frame 1 of the sheet but OUTSIDE
 *    frame 0's rect: coloured only when the whole sheet is drawn.
 *    Points were picked from the committed sheet PNGs (opaque pixels
 *    beyond frame 0's right edge): player white/blue detail, coin
 *    dark-gold edge, goal red flag tip.
 *
 * Screenshots go to /tmp/ux-fix-150/ for human inspection.
 *
 * @full — needs the WASM engine and the dev-server /examples/ route.
 * Config: playwright.task150.config.ts (port 53150).
 */

const SCREENSHOT_DIR = "/tmp/ux-fix-150";
const LOAD_TIMEOUT = 60_000;
const PLAYER_ID = "ent_1797434285395_1b40";
const COIN_ID = "ent_1797434426989_c3dg";
const GOAL_ID = "ent_1797434485887_7t3i";

function log150(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK150[${name}] ` + JSON.stringify(data));
}

interface Rgb {
  r: number;
  g: number;
  b: number;
}

interface CanvasProbe {
  samples: Record<string, Rgb | null>;
  /** FNV-1a hash over the decoded RGBA bytes (first-vs-stable compare). */
  hash: string;
  width: number;
  height: number;
}

/** Screenshot the Bevy canvas and sample world points (origin = canvas
 *  centre, +y up, 1 unit ≈ 1 CSS px), exactly as task57/task59 probe. */
async function probeCanvas(
  page: Page,
  points: Record<string, { x: number; y: number }>,
  shotPath?: string,
): Promise<CanvasProbe> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot(
    shotPath ? { path: shotPath } : undefined,
  );
  const result = await page.evaluate(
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
      const samples: Record<string, { r: number; g: number; b: number } | null> =
        {};
      for (const [name, p] of Object.entries(pts)) {
        samples[name] = px(boxWidth / 2 + p.x, boxHeight / 2 - p.y);
      }
      let hash = 0x811c9dc5;
      for (let i = 0; i < data.length; i++) {
        hash ^= data[i];
        hash = Math.imul(hash, 0x01000193) >>> 0;
      }
      return {
        samples,
        hash: hash.toString(16),
        width: bitmap.width,
        height: bitmap.height,
      };
    },
    {
      b64: shot.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      pts: points,
    },
  );
  return result as CanvasProbe;
}

// Sheet palette (committed demo PNGs):
//  player frame = blue (50,120,255) body + white (255,255,255) detail
//  coin   frame = bright gold (255,210,40) core, dark gold (190,130,0) edge
//  goal   frame = red (240,60,60) flag
const isPlayerBlue = (c: Rgb | null): boolean =>
  !!c && c.b > 200 && c.r < 120 && c.g > 80 && c.g < 180;
const isWhite = (c: Rgb | null): boolean =>
  !!c && c.r > 200 && c.g > 200 && c.b > 200;
const isCoinBright = (c: Rgb | null): boolean =>
  !!c && c.r > 200 && c.g > 150 && c.b < 110;
const isCoinDarkGold = (c: Rgb | null): boolean =>
  !!c && c.r > 140 && c.r < 225 && c.g > 90 && c.g < 175 && c.b < 90;
const isGoalRed = (c: Rgb | null): boolean =>
  !!c && c.r > 190 && c.g < 130 && c.b < 130;

const PROBES = {
  // Inside frame 0 as POSTERED (centred on the entity: frame 0's rect
  // spans entity centre ± frame size/2). Coloured with the poster; the
  // sheet rendering colours them too (frame 0 overlaps there), proving
  // only that the sprite rendered — the sheet-only points below decide.
  playerIn: { x: -272, y: -199 },
  coinIn: { x: 40, y: -55 },
  goalIn: { x: 308, y: -176 },
  // Inside sheet frame 1 but outside frame 0 (coloured ONLY with sheet):
  playerSheetWhite: { x: -230, y: -193 },
  playerSheetBlue: { x: -228, y: -183 },
  coinSheet: { x: 58, y: -45 },
  goalSheet: { x: 362, y: -181 },
};

test.describe(
  "TASK-150 first frame in Edit shows clip frame 0, not the whole sheet",
  { tag: ["@full"] },
  () => {
    test("open demo: first Edit frame == stable frame, single sprite per bound entity", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      mkdirSync(SCREENSHOT_DIR, { recursive: true });
      const pageErrors: string[] = [];
      page.on("pageerror", (e) => pageErrors.push(String(e)));

      await page.setViewportSize({ width: 1600, height: 1000 });
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page);
      // TASK-360: demo now opens from the File menu (banner removed).
      await page.locator('[data-testid="menu-file"] .menu-trigger').click();
      const openDemoBtn = page.locator(
        '[data-testid="open-demo-plataformas-btn"]',
      );
      await expect(openDemoBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
      await openDemoBtn.click();

      const panel = page.locator('[data-testid="hierarchy-panel"]');
      await expect(panel).toContainText("Player", { timeout: LOAD_TIMEOUT });
      await expect(panel).toContainText("Coin", { timeout: LOAD_TIMEOUT });
      await expect(panel).toContainText("Goal", { timeout: LOAD_TIMEOUT });
      await expect(page.getByText("5 entities")).toBeVisible({
        timeout: LOAD_TIMEOUT,
      });

      // FIRST presented frame after load: two rAFs only, no poll loop
      // that could wait the transient away.
      await page.evaluate(
        () =>
          new Promise<void>((resolve) => {
            requestAnimationFrame(() =>
              requestAnimationFrame(() => resolve()),
            );
          }),
      );
      const first = await probeCanvas(
        page,
        PROBES,
        `${SCREENSHOT_DIR}/first-frame-edit.png`,
      );
      log150("first-frame", { ...first });

      // Frame-0 interiors must show the sprites at all.
      expect(
        isPlayerBlue(first.samples.playerIn),
        `first frame: player frame-0 interior is player blue (got ${JSON.stringify(first.samples.playerIn)})`,
      ).toBe(true);
      expect(
        isCoinBright(first.samples.coinIn),
        `first frame: coin frame-0 interior is bright gold (got ${JSON.stringify(first.samples.coinIn)})`,
      ).toBe(true);
      expect(
        isGoalRed(first.samples.goalIn),
        `first frame: goal frame-0 interior is flag red (got ${JSON.stringify(first.samples.goalIn)})`,
      ).toBe(true);

      // Sheet-only areas must NOT show frame-1 pixels: the whole sheet
      // is the F-17 duplicate (two players/coins/flags) defect.
      expect(
        isWhite(first.samples.playerSheetWhite),
        `first frame: no player sheet frame-1 white detail right of frame 0 (got ${JSON.stringify(first.samples.playerSheetWhite)})`,
      ).toBe(false);
      expect(
        isPlayerBlue(first.samples.playerSheetBlue),
        `first frame: no second player body right of frame 0 (got ${JSON.stringify(first.samples.playerSheetBlue)})`,
      ).toBe(false);
      expect(
        isCoinDarkGold(first.samples.coinSheet),
        `first frame: no second coin right of frame 0 (got ${JSON.stringify(first.samples.coinSheet)})`,
      ).toBe(false);
      expect(
        isGoalRed(first.samples.goalSheet),
        `first frame: no second flag right of frame 0 (got ${JSON.stringify(first.samples.goalSheet)})`,
      ).toBe(false);

      // STABLE frame 1.5 s later: pixel-identical to the first frame.
      await page.waitForTimeout(1_500);
      const stable = await probeCanvas(
        page,
        PROBES,
        `${SCREENSHOT_DIR}/stable-frame-edit.png`,
      );
      log150("stable-frame", { ...stable });
      expect(
        stable.hash,
        `stable Edit frame is pixel-identical to the first frame (first=${first.hash} stable=${stable.hash})`,
      ).toBe(first.hash);

      // The Edit poster is not playback: no live clip state exists.
      const states = await page.evaluate(
        (ids: string[]) =>
          ids.map((id) => {
            const raw = (window as any).__editorTest__.get_animation_state?.(id);
            const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
            return { id, clip: parsed?.clip ?? null };
          }),
        [PLAYER_ID, COIN_ID, GOAL_ID],
      );
      log150("edit-playback-states", { states });
      for (const s of states) {
        expect(
          s.clip,
          `Edit poster for ${s.id} has no live playback state`,
        ).toBeNull();
      }

      // TASK-169: explicit Stop (Inspector Animation section) must not
      // bring the whole sheet back. Play each bound entity first so a
      // real playback state exists, then Stop it; afterwards the
      // auto-play poster (frame 0) must be what Edit shows — one
      // sprite per entity, pixel-identical to the stable poster.
      const boundEntities = [
        { id: PLAYER_ID, label: "Player" },
        { id: COIN_ID, label: "Coin" },
        { id: GOAL_ID, label: "Goal" },
      ];
      const posterAgain = (p: CanvasProbe): boolean =>
        isPlayerBlue(p.samples.playerIn) &&
        isCoinBright(p.samples.coinIn) &&
        isGoalRed(p.samples.goalIn) &&
        !isWhite(p.samples.playerSheetWhite) &&
        !isPlayerBlue(p.samples.playerSheetBlue) &&
        !isCoinDarkGold(p.samples.coinSheet) &&
        !isGoalRed(p.samples.goalSheet);
      // Opening the demo leaves the Logic document in front; the
      // Inspector (and its Animation section) lives in the Scene
      // workspace, so activate the Scene tab first and re-baseline
      // the stable poster from that layout.
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-scene"]'),
      ).toHaveAttribute("aria-selected", "true", { timeout: 30_000 });
      await page.waitForTimeout(500);
      const posterBaseline = await probeCanvas(page, PROBES);
      log150("poster-baseline-scene-tab", { ...posterBaseline });
      expect(
        posterAgain(posterBaseline),
        "Scene-tab stable poster shows one frame per bound entity",
      ).toBe(true);
      // Click the row's name span, not the row centre: the demo actors
      // are logic-bound, so their rows carry an "Open Logic" button a
      // centre click would hit (switching to the Logic document).
      const selectBoundEntity = async (id: string): Promise<void> => {
        await page
          .locator(`[data-testid="hierarchy-entity-${id}"] .name`)
          .click();
        await expect(
          page.locator('[data-testid="animation-clip-section"]'),
        ).toBeVisible({ timeout: 30_000 });
      };
      for (const { id, label } of boundEntities) {
        await selectBoundEntity(id);
        await page.locator('[data-testid="clip-play-btn"]').click();
        await expect(page.locator('[data-testid="clip-status"]')).toContainText(
          "playing",
          { timeout: 30_000 },
        );
        log150("after-play", { label });
      }
      for (const { id, label } of boundEntities) {
        await selectBoundEntity(id);
        await page.locator('[data-testid="clip-stop-btn"]').click();
        await expect(page.locator('[data-testid="clip-status"]')).toContainText(
          "stopped",
          { timeout: 30_000 },
        );
        log150("after-stop-click", { label });
      }
      // No live playback state may survive the stops either.
      await expect
        .poll(
          async () => {
            const clips = await page.evaluate(
              (ids: string[]) =>
                ids.map((id) => {
                  const r = (window as any).__editorTest__.get_animation_state?.(id);
                  const p = typeof r === "string" ? JSON.parse(r) : r;
                  return p?.clip ?? null;
                }),
              [PLAYER_ID, COIN_ID, GOAL_ID],
            );
            return clips;
          },
          { timeout: 30_000 },
        )
        .toEqual([null, null, null]);

      // Poll until the presented frame shows the poster again (stop
      // drains asynchronously in the engine), then judge that frame.
      const stopDeadline = Date.now() + 30_000;
      let afterStop = await probeCanvas(
        page,
        PROBES,
        `${SCREENSHOT_DIR}/after-stop-edit.png`,
      );
      while (!posterAgain(afterStop) && Date.now() < stopDeadline) {
        await page.waitForTimeout(500);
        afterStop = await probeCanvas(page, PROBES);
      }
      log150("after-stop", { ...afterStop });
      expect(
        isPlayerBlue(afterStop.samples.playerIn),
        `after Stop: player frame-0 interior is player blue (got ${JSON.stringify(afterStop.samples.playerIn)})`,
      ).toBe(true);
      expect(
        isCoinBright(afterStop.samples.coinIn),
        `after Stop: coin frame-0 interior is bright gold (got ${JSON.stringify(afterStop.samples.coinIn)})`,
      ).toBe(true);
      expect(
        isGoalRed(afterStop.samples.goalIn),
        `after Stop: goal frame-0 interior is flag red (got ${JSON.stringify(afterStop.samples.goalIn)})`,
      ).toBe(true);
      expect(
        isWhite(afterStop.samples.playerSheetWhite),
        `after Stop: no player sheet frame-1 white detail right of frame 0 (got ${JSON.stringify(afterStop.samples.playerSheetWhite)})`,
      ).toBe(false);
      expect(
        isPlayerBlue(afterStop.samples.playerSheetBlue),
        `after Stop: no second player body right of frame 0 (got ${JSON.stringify(afterStop.samples.playerSheetBlue)})`,
      ).toBe(false);
      expect(
        isCoinDarkGold(afterStop.samples.coinSheet),
        `after Stop: no second coin right of frame 0 (got ${JSON.stringify(afterStop.samples.coinSheet)})`,
      ).toBe(false);
      expect(
        isGoalRed(afterStop.samples.goalSheet),
        `after Stop: no second flag right of frame 0 (got ${JSON.stringify(afterStop.samples.goalSheet)})`,
      ).toBe(false);
      // The whole-canvas hash is the stable poster's hash again: Stop
      // restored one frame per bound entity, not the sheets.
      expect(
        afterStop.hash,
        `after Stop the Edit frame is pixel-identical to the stable poster (baseline=${posterBaseline.hash} afterStop=${afterStop.hash})`,
      ).toBe(posterBaseline.hash);

      // And it stays put (no playback state creeps back in Edit).
      await page.waitForTimeout(1_500);
      const afterStopStable = await probeCanvas(
        page,
        PROBES,
        `${SCREENSHOT_DIR}/after-stop-stable-edit.png`,
      );
      log150("after-stop-stable", { ...afterStopStable });
      expect(
        afterStopStable.hash,
        `post-Stop Edit frame stays identical to the stable poster (baseline=${posterBaseline.hash} afterStopStable=${afterStopStable.hash})`,
      ).toBe(posterBaseline.hash);

      await page.screenshot({
        path: `${SCREENSHOT_DIR}/first-frame-full-page.png`,
        fullPage: true,
      });
      expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual(
        [],
      );
    });
  },
);
