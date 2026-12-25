import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-340 — idle React commit count (render proxy) before/after.
 *
 * Method (identical before and after): install a React DevTools hook
 * via addInitScript counting `onCommitFiberRoot` calls (one per React
 * commit of the app root), boot the editor on an own-port Vite, seed a
 * 20-entity scene bridge-direct, settle 3 s, reset the counter, then
 * count commits over a fixed 10 s idle window with the scene open.
 * Result logged as `TASK340[commits] {json}`; commits/min = count*6.
 *
 * Run: npx playwright test tests/task340-render-count.spec.ts
 *      --config=playwright.task340.config.ts
 */

const WASM_LOAD_TIMEOUT = 180_000;
const IDLE_MS = 10_000;

async function boot(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as {
      __t340commits: number;
      __REACT_DEVTOOLS_GLOBAL_HOOK__: unknown;
    };
    w.__t340commits = 0;
    (w as unknown as { __t340times: number[] }).__t340times = [];
    w.__REACT_DEVTOOLS_GLOBAL_HOOK__ = {
      renderers: new Map(),
      supportsFiber: true,
      inject: () => {},
      onCommitFiberRoot: () => {
        w.__t340commits += 1;
        (w as unknown as { __t340times: number[] }).__t340times.push(
          performance.now(),
        );
      },
    };
  });
  // Double-goto: first load absorbs the vite wasm plugin reload.
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__.load_scene_json === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  // Seed a small example scene (bridge-direct, like task53).
  await page.evaluate(() => {
    const entities = Array.from({ length: 20 }, (_, i) => ({
      id: `e${i}`,
      name: `Entity${i}`,
      components: [
        { type_id: "editor.Name", values: { name: `Entity${i}` } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: (i % 5) * 10, y: Math.floor(i / 5) * 10 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    }));
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task340-main",
        name: "task340-main",
        entities,
      }),
    );
  });
  await page.waitForTimeout(3000);
}

test("TASK-340 idle commits over 10s", async ({ page }) => {
  test.setTimeout(300_000);
  await boot(page);
  const sceneText = await page
    .locator('[data-testid="status-segment-scene"]')
    .innerText();
  await page.evaluate(() => {
    (window as any).__t340commits = 0;
    (window as any).__t340times = [];
  });
  await page.waitForTimeout(IDLE_MS);
  const commits = await page.evaluate(
    () => (window as any).__t340commits as number,
  );
  const deltas = await page.evaluate(() => {
    const t = (window as any).__t340times as number[];
    return t.slice(1).map((v, i) => Math.round(v - t[i]));
  });
  // eslint-disable-next-line no-console
  console.log(`TASK340[deltas] ${JSON.stringify(deltas)}`);
  // eslint-disable-next-line no-console
  console.log(
    `TASK340[commits] ${JSON.stringify({ commits, perMin: commits * 6, sceneText, idleMs: IDLE_MS })}`,
  );
  // Scene actually open (same precondition as the BEFORE run).
  expect(sceneText).toContain("task340-main");
  // Regression bound: pre-TASK-340 HEAD committed 90 times in this
  // window (540/min) from sub-second polls; the event-driven code
  // must stay well under that. Remaining commits are live-metric
  // changes at display precision on the ≥1 s telemetry cadence.
  expect(commits).toBeLessThanOrEqual(40);
});
