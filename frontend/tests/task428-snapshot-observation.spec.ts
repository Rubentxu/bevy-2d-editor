import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task428-snapshot-observation (TASK-428, DT-R6-11/12) — GUI witness
 * for the single-observation snapshot publish in `useSceneState`:
 * document + revision must come from ONE observation, the
 * `setTimeout(0)` deferral between dispatch and scene-change
 * notification is gone, and recovery (poll/focus/event) still
 * converges after bridge-direct mutations.
 *
 * Probe: wraps the bridge snapshot/revision/dispatch exports and
 * counts calls per phase. Run with TASK428_PHASE=before on the
 * pre-fix code to record the baseline counts (assertions relaxed);
 * default phase asserts the AFTER contract:
 * - idle: zero snapshot calls (revision poll only)
 * - bridge-direct rename (event path): exactly 1 snapshot fetch
 * - focus with no change: 0 snapshot calls
 * - two rapid bridge-direct creates + focus: both reflected
 *   (recovery preserved, no lost update)
 *
 * Config: playwright.task428.config.ts (own port 53128; the shared
 * dev server on :5173 is not reused).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const PHASE = process.env.TASK428_PHASE ?? "after";

function log428(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK428[${name}] ` + JSON.stringify(data));
}

async function bootToBrowser(page: Page): Promise<void> {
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
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_scene_revision === "function" &&
      typeof (window as any).__editorTest__.dispatch_command === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(2000);
}

interface ProbeCounts {
  snapCalls: number;
  revCalls: number;
  obsCalls: number;
  dispatchCalls: number;
}

async function installProbe(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const fresh = (): ProbeCounts => ({
      snapCalls: 0,
      revCalls: 0,
      obsCalls: 0,
      dispatchCalls: 0,
    });
    w.__t428 = fresh();
    const wrap = (name: string, key: keyof ProbeCounts) => {
      const orig = (w as any).__editorTest__[name].bind(w);
      (w as any).__editorTest__[name] = (...args: unknown[]) => {
        w.__t428[key]++;
        return orig(...args);
      };
    };
    wrap("get_scene_snapshot", "snapCalls");
    wrap("get_scene_revision", "revCalls");
    if (typeof (w as any).__editorTest__.get_scene_observation === "function") {
      wrap("get_scene_observation", "obsCalls");
    }
    wrap("dispatch_command", "dispatchCalls");
    w.__t428Reset = () => {
      w.__t428 = fresh();
    };
  });
}

async function resetProbe(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__t428Reset());
}

async function readProbe(page: Page): Promise<ProbeCounts> {
  return (await page.evaluate(() => (window as any).__t428)) as ProbeCounts;
}

function dispatchEnvelope(command: Record<string, unknown>): string {
  return JSON.stringify({
    command,
    metadata: { authorship: "task428", timestamp: 0 },
  });
}

async function seedScene(page: Page): Promise<void> {
  await page.evaluate(() => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "t428-seed",
        name: "t428-seed",
        entities: [
          { id: "t428a", name: "Alpha", components: [] },
          { id: "t428b", name: "Beta", components: [] },
        ],
      }),
    );
  });
  await expect(
    page.locator('[data-testid="hierarchy-entity-t428a"]'),
  ).toContainText("Alpha", { timeout: 15_000 });
}

test.describe("TASK-428 single-observation snapshot (GUI witness)", () => {
  test("idle: revision poll only, zero snapshot fetches", async ({ page }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(2500);
    await installProbe(page);
    await resetProbe(page);
    await page.waitForTimeout(6000);
    const counts = await readProbe(page);
    log428("idle-6s", { phase: PHASE, ...counts });
    if (PHASE !== "before") {
      expect(counts.snapCalls).toBe(0);
      // 5 s degraded poll: at most 2 cheap revision reads in 6 s.
      expect(counts.revCalls).toBeLessThanOrEqual(2);
    }
  });

  test("bridge-direct rename via event: exactly one snapshot fetch", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(2500);
    await installProbe(page);
    await resetProbe(page);
    await page.evaluate(
      (env) => (window as any).__editorTest__.dispatch_command(env),
      dispatchEnvelope({
        type: "RenameEntity",
        entity_id: "t428a",
        new_name: "AlphaRenamed",
      }),
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t428a"]'),
    ).toContainText("AlphaRenamed", { timeout: 15_000 });
    await page.waitForTimeout(500);
    const counts = await readProbe(page);
    log428("bridge-rename", { phase: PHASE, ...counts });
    if (PHASE !== "before") {
      // TASK-438 update: the publish observation now comes from
      // ONE coherent Rust read per useSceneState instance (App +
      // StatusBar both mount the hook): obs=2, no legacy snapshot
      // fetch, no retry storm. The TASK-428 bracket measured
      // snap=2/rev<=6 on this same path (see BEFORE baseline).
      expect(counts.obsCalls).toBe(2);
      expect(counts.snapCalls).toBe(0);
      expect(counts.revCalls).toBeLessThanOrEqual(6);
      expect(counts.dispatchCalls).toBe(1);
    }
  });

  test("focus without change: zero snapshot fetches", async ({ page }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(2500);
    await installProbe(page);
    await resetProbe(page);
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.waitForTimeout(800);
    const counts = await readProbe(page);
    log428("focus-no-change", { phase: PHASE, ...counts });
    if (PHASE !== "before") {
      expect(counts.snapCalls).toBe(0);
    }
  });

  test("two rapid bridge-direct creates + focus: no lost update", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(2500);
    await page.evaluate(
      (envs) => {
        const w = window as any;
        void w.__editorTest__.dispatch_command(envs[0]);
        void w.__editorTest__.dispatch_command(envs[1]);
      },
      [
        dispatchEnvelope({
          type: "CreateEntity",
          id: "t428c",
          name: "Gamma",
          components: [],
        }),
        dispatchEnvelope({
          type: "CreateEntity",
          id: "t428d",
          name: "Delta",
          components: [],
        }),
      ],
    );
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(
      page.locator('[data-testid="hierarchy-entity-t428c"]'),
    ).toContainText("Gamma", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t428d"]'),
    ).toContainText("Delta", { timeout: 15_000 });
    log428("rapid-creates-focus", { phase: PHASE, recovered: true });
  });
});
