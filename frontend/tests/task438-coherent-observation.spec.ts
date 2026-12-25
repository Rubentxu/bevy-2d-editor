import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task438-coherent-observation (TASK-438) — GUI witness for the
 * single-read coherent scene observation: `get_scene_observation`
 * returns snapshot + revision token from ONE Rust read of the
 * focus slot, the gateway publishes it without the legacy
 * rev→snapshot→rev bracket, and reloads never reissue a token.
 *
 * Probe: wraps the `__editorTest__` bridge exports (which delegate
 * to the same registry the gateway calls) and counts calls per
 * phase, mirroring task428-snapshot-observation.spec.ts.
 *
 * Config: playwright.task428.config.ts (own port 53128; the shared
 * dev server on :5173 is not reused).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log438(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK438[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.get_scene_observation ===
        "function" &&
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
    w.__t438 = fresh();
    const wrap = (name: string, key: keyof ProbeCounts) => {
      const orig = (w as any).__editorTest__[name].bind(w);
      (w as any).__editorTest__[name] = (...args: unknown[]) => {
        w.__t438[key]++;
        return orig(...args);
      };
    };
    wrap("get_scene_snapshot", "snapCalls");
    wrap("get_scene_revision", "revCalls");
    wrap("get_scene_observation", "obsCalls");
    wrap("dispatch_command", "dispatchCalls");
    w.__t438Reset = () => {
      w.__t438 = fresh();
    };
  });
}

async function resetProbe(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__t438Reset());
}

async function readProbe(page: Page): Promise<ProbeCounts> {
  return (await page.evaluate(() => (window as any).__t438)) as ProbeCounts;
}

function dispatchEnvelope(command: Record<string, unknown>): string {
  return JSON.stringify({
    command,
    metadata: { authorship: "task438", timestamp: 0 },
  });
}

async function seedScene(page: Page): Promise<void> {
  await page.evaluate(() => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "t438-seed",
        name: "t438-seed",
        entities: [
          { id: "t438a", name: "Alpha", components: [] },
          { id: "t438b", name: "Beta", components: [] },
        ],
      }),
    );
  });
  await expect(
    page.locator('[data-testid="hierarchy-entity-t438a"]'),
  ).toContainText("Alpha", { timeout: 15_000 });
}

test.describe("TASK-438 coherent observation from Rust (GUI witness)", () => {
  test("single Rust read returns a pair matching the legacy reads at rest", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(1500);
    const result = await page.evaluate(() => {
      const w = (window as any).__editorTest__;
      const rawObservation = w.get_scene_observation();
      const observation =
        typeof rawObservation === "string"
          ? JSON.parse(rawObservation)
          : rawObservation;
      const legacyRevision = w.get_scene_revision();
      const rawSnapshot = w.get_scene_snapshot();
      const legacySnapshot =
        rawSnapshot === null || rawSnapshot === undefined
          ? null
          : typeof rawSnapshot === "string"
            ? JSON.parse(rawSnapshot)
            : rawSnapshot;
      return { observation, legacyRevision, legacySnapshot };
    });
    log438("pair-at-rest", {
      revision: result.observation?.revision,
      legacyRevision: result.legacyRevision,
    });
    expect(typeof result.observation?.revision).toBe("string");
    expect(result.observation.revision).toMatch(/^\d+:t438-seed$/);
    expect(result.observation.revision).not.toBe("0:");
    expect(result.observation.snapshot?.scene_id).toBe("t438-seed");
    expect(
      (result.observation.snapshot?.entities ?? []).some(
        (e: { id: string }) => e.id === "t438a",
      ),
    ).toBe(true);
    // At rest the single-read pair must agree with the legacy
    // separate reads (same slot, same instant, no mutation between).
    expect(result.observation.revision).toBe(result.legacyRevision);
    expect(result.observation.snapshot).toEqual(result.legacySnapshot);
  });

  test("bridge-direct rename recovers via the coherent lane (no legacy snapshot fetch)", async ({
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
        entity_id: "t438a",
        new_name: "AlphaRenamed",
      }),
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t438a"]'),
    ).toContainText("AlphaRenamed", { timeout: 15_000 });
    await page.waitForTimeout(500);
    const counts = await readProbe(page);
    log438("bridge-rename", { ...counts });
    // The publish path observed coherently: at least one hook
    // instance fetched through the single-read export, and no
    // legacy snapshot read was needed to publish.
    expect(counts.obsCalls).toBeGreaterThanOrEqual(1);
    expect(counts.snapCalls).toBe(0);
    expect(counts.dispatchCalls).toBe(1);
  });

  test("reload of the same scene never reissues the observed token", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(1500);
    const first = await page.evaluate(() => {
      const w = (window as any).__editorTest__;
      const raw = w.get_scene_observation();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(first.revision).toMatch(/^\d+:t438-seed$/);
    // Reload the same scene id with different content.
    await page.evaluate(() => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "t438-seed",
          name: "t438-seed",
          entities: [{ id: "t438z", name: "Reloaded", components: [] }],
        }),
      );
    });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t438z"]'),
    ).toContainText("Reloaded", { timeout: 15_000 });
    await page.waitForTimeout(1000);
    const second = await page.evaluate(() => {
      const w = (window as any).__editorTest__;
      const raw = w.get_scene_observation();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    log438("reload", { first: first.revision, second: second.revision });
    expect(second.revision).toMatch(/^\d+:t438-seed$/);
    expect(second.revision).not.toBe(first.revision);
    expect(
      (second.snapshot?.entities ?? []).some(
        (e: { id: string }) => e.id === "t438z",
      ),
    ).toBe(true);
  });

  test("real-WASM latency: one coherent read vs the legacy trio", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await seedScene(page);
    await page.waitForTimeout(1500);
    const timing = await page.evaluate(() => {
      const w = (window as any).__editorTest__;
      const iterations = 300;
      const parse = (raw: unknown) =>
        typeof raw === "string" ? JSON.parse(raw) : raw;
      // Warmup.
      for (let i = 0; i < 20; i++) {
        parse(w.get_scene_observation());
        w.get_scene_revision();
        parse(w.get_scene_snapshot());
        w.get_scene_revision();
      }
      let coherentStart = performance.now();
      let coherentRevision = "";
      for (let i = 0; i < iterations; i++) {
        coherentRevision = parse(w.get_scene_observation()).revision;
      }
      const coherentMs = performance.now() - coherentStart;
      coherentStart = performance.now();
      let bracketRevision = "";
      for (let i = 0; i < iterations; i++) {
        bracketRevision = w.get_scene_revision();
        parse(w.get_scene_snapshot());
        bracketRevision = w.get_scene_revision();
      }
      const bracketMs = performance.now() - coherentStart;
      return { iterations, coherentMs, bracketMs, coherentRevision, bracketRevision };
    });
    log438("latency", { ...timing });
    expect(timing.coherentRevision).toBe(timing.bracketRevision);
    expect(timing.coherentMs).toBeLessThan(timing.bracketMs);
  });
});
