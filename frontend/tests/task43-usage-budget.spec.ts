import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { mountSampleInOpfs } from "./helpers/sample-loader";

/**
 * task43-usage-budget (TASK-43) — usage-budget validation vs H0.06/G6.
 *
 * MEASUREMENT ONLY: this spec asserts sanity (counts, spot-checks) and
 * logs one `TASK43[<name>] {json}` line per corpus with wall-clock
 * timings. It deliberately sets NO numeric budget assertions: TASK-43
 * judges measured values against the H0.06 baseline (TASK-6 notes),
 * the G6 corpus budgets (docs/sddk/g6-performance-corpus), and the
 * TASK-33 native bench, and records PASS/REGRESSED/NO-BASELINE verdicts
 * in crates/editor-model/examples/task43_results.md.
 *
 * Corpora replicate the H0.06 method (baseline-cycle.spec.ts) where it
 * exists so numbers are comparable: same scene shapes, same in-page
 * performance.now() timings, same reload-based reopen. Deltas:
 *   - startup cold/warm separated (H0.06 only had composite reopen);
 *   - 10k entities (H0.06 max was 2000; G6 OPFS prebuild of 10k timed
 *     out — here load is via in-memory load_scene_json, OPFS save is
 *     timed separately with an in-page race guard);
 *   - tile paint/erase 200 cells with ok/err counting (G6 P2 method:
 *     one page.evaluate roundtrip per cell, so IPC is included);
 *   - logic-graph dispatch percentiles over 50 samples (G6 P5);
 *   - OPFS repeated-reload correctness spot-checks (rename persists).
 *
 * Profile: set TASK43_PROFILE=devserver|production to label lines.
 * devserver = vite dev server + release wasm (H0.06-comparable);
 * production = vite build output served by `vite preview`.
 * Both must be built from the same release wasm (see results file).
 *
 * @full — runs in the full cohort (needs WASM engine + OPFS).
 */

const WASM_LOAD_TIMEOUT = 90_000;
const PROFILE = process.env.TASK43_PROFILE ?? "unset";

function log43(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK43[${name}] ` + JSON.stringify({ profile: PROFILE, ...data }));
}

/** Nearest-rank percentiles over samples (n small → p95 ≈ max, noted). */
function pct(samples: number[]): {
  n: number;
  p50: number;
  p95: number;
  min: number;
  max: number;
  mean: number;
} {
  const s = [...samples].sort((a, b) => a - b);
  const rank = (q: number) => s[Math.min(s.length - 1, Math.ceil(q * s.length) - 1)] ?? 0;
  return {
    n: s.length,
    p50: rank(0.5),
    p95: rank(0.95),
    min: s[0] ?? 0,
    max: s[s.length - 1] ?? 0,
    mean: s.reduce((a, b) => a + b, 0) / Math.max(1, s.length),
  };
}

function emptySceneJson() {
  return {
    version: "1",
    scene_id: "task43-empty",
    name: "Task43 Empty",
    entities: [] as Array<{ id: string; name: string }>,
  };
}

function largeSceneJson(count = 2000) {
  return {
    version: "1",
    scene_id: "task43-large",
    name: "Task43 Large",
    entities: Array.from({ length: count }, (_, i) => ({
      id: `task43_e${i}`,
      name: `Entity${i}`,
      components: [],
    })),
  };
}

/** H0.06 timedCycle replica (baseline-cycle.spec.ts): create/edit/play/save. */
async function timedCycle(
  page: Page,
  sceneName: string,
): Promise<Record<string, number>> {
  return page.evaluate(async (sceneName) => {
    const t: Record<string, number> = {};
    let t0 = performance.now();
    for (let i = 0; i < 10; i++) {
      (window as any).dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: `task43_cycle_e${i}`,
            name: `CycleEntity${i}`,
            components: [
              { type_id: "editor.Name", values: { name: `CycleEntity${i}` } },
            ],
          },
          metadata: { authorship: "task43", timestamp: 0 },
        }),
      );
    }
    const snapAfterCreate = JSON.parse((window as any).get_scene_snapshot())
      .entities.length;
    t.createMs = performance.now() - t0;
    t0 = performance.now();
    (window as any).dispatch_command(
      JSON.stringify({
        command: {
          type: "SetComponentField",
          entity_id: "task43_cycle_e0",
          type_id: "editor.Name",
          field_path: "name",
          value: "EditedName",
        },
        metadata: { authorship: "task43", timestamp: 0 },
      }),
    );
    t.editMs = performance.now() - t0;
    t0 = performance.now();
    (window as any).enter_play_mode();
    await new Promise((r) => setTimeout(r, 300));
    (window as any).exit_play_mode();
    t.playRoundtripMs = performance.now() - t0;
    t0 = performance.now();
    await (window as any).save_scene(sceneName);
    t.saveMs = performance.now() - t0;
    (window as any).__task43Sanity = { snapAfterCreate };
    return t;
  }, sceneName);
}

async function snapshotCount(page: Page): Promise<number> {
  return page.evaluate(
    () => JSON.parse((window as any).get_scene_snapshot()).entities.length,
  );
}

/** Cold goto→ready plus 3 warm reloads→ready, with nav/resource timing. */
async function startupTimings(page: Page): Promise<{
  coldMs: number;
  warm: ReturnType<typeof pct>;
  nav: Record<string, number>;
  wasmResource: Record<string, number>;
  ua: string;
}> {
  const coldStart = Date.now();
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  const coldMs = Date.now() - coldStart;
  const nav = await page.evaluate(() => {
    const e = performance
      .getEntriesByType("navigation")
      .at(0) as PerformanceNavigationTiming | undefined;
    const wasm = performance
      .getEntriesByType("resource")
      .filter((r) => r.name.endsWith(".wasm"))
      .map((r) => ({
        transferSize: r.transferSize,
        encodedBodySize: r.encodedBodySize,
        decodedBodySize: r.decodedBodySize,
      }))
      .at(0);
    return {
      nav: {
        responseEnd: Math.round(e?.responseEnd ?? 0),
        domContentLoaded: Math.round(e?.domContentLoadedEventEnd ?? 0),
        loadEvent: Math.round(e?.loadEventEnd ?? 0),
      },
      wasmResource: wasm ?? {},
      ua: navigator.userAgent,
    };
  });
  const warmSamples: number[] = [];
  for (let i = 0; i < 3; i++) {
    const s = Date.now();
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    warmSamples.push(Date.now() - s);
  }
  return { coldMs, warm: pct(warmSamples), nav: nav.nav, wasmResource: nav.wasmResource, ua: nav.ua };
}

test.describe("task43 usage budget measurements", { tag: ["@full"] }, () => {
  test("startup: cold goto and warm reloads to editor-ready", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    const browserVersion = page.context().browser()?.version() ?? "unknown";
    const r = await startupTimings(page);
    log43("startup", {
      browserVersion,
      ua: r.ua,
      coldMs: r.coldMs,
      warmReloadReady: r.warm,
      navTimingMs: r.nav,
      wasmResource: r.wasmResource,
    });
    expect(r.coldMs).toBeGreaterThan(0);
  });

  test("H0.06 corpus 1 replica: empty project cycle", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(
      (scene) => (window as any).load_scene_json(JSON.stringify(scene)),
      emptySceneJson(),
    );
    const timings = await timedCycle(page, "task43-empty");
    const sanity = await page.evaluate(() => (window as any).__task43Sanity);
    expect(sanity.snapAfterCreate).toBe(10);
    const reopenStart = Date.now();
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(() => (window as any).load_scene("task43-empty"));
    const entities = await snapshotCount(page);
    const reopenMs = Date.now() - reopenStart;
    expect(entities).toBe(10);
    log43("h006-empty", { ...timings, reopenMs, entitiesAfterReopen: entities });
  });

  test("H0.06 corpus 2 replica: platformer-minimal sample cycle", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const mountStart = Date.now();
    await mountSampleInOpfs(page);
    const mountMs = Date.now() - mountStart;
    const reopenStart = Date.now();
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const loadProjectResult = await page.evaluate(() => {
      const t0 = performance.now();
      const res = (window as any).load_project();
      return { ms: performance.now() - t0, res: String(res) };
    });
    const reopenMs = Date.now() - reopenStart;
    const scenes = await page.evaluate(() => (window as any).list_scenes());
    const sceneNames =
      typeof scenes === "string" ? JSON.parse(scenes) : (scenes ?? []);
    const listLen = Array.isArray(sceneNames)
      ? sceneNames.length
      : (sceneNames.scenes ?? []).length;
    expect(listLen).toBeGreaterThan(0);
    const cycle = await timedCycle(page, "task43-sample-cycle");
    const entities = await snapshotCount(page);
    log43("h006-platformer", {
      mountMs,
      loadProjectMs: loadProjectResult.ms,
      reopenMs,
      ...cycle,
      entitiesAfterReopen: entities,
      scenes: listLen,
    });
  });

  test("H0.06 corpus 3 replica: large-2000 load/edit/save/reopen", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const loadMs = await page.evaluate((scene) => {
      const t0 = performance.now();
      (window as any).load_scene_json(JSON.stringify(scene));
      return performance.now() - t0;
    }, largeSceneJson(2000));
    expect(await snapshotCount(page)).toBe(2000);
    const editMs = await page.evaluate(() => {
      const t0 = performance.now();
      (window as any).dispatch_command(
        JSON.stringify({
          command: {
            type: "RenameEntity",
            entity_id: "task43_e1500",
            new_name: "Renamed1500",
          },
          metadata: { authorship: "task43", timestamp: 0 },
        }),
      );
      return performance.now() - t0;
    });
    const saveMs = await page.evaluate(async () => {
      const t0 = performance.now();
      await (window as any).save_scene("task43-large");
      return performance.now() - t0;
    });
    const reopenStart = Date.now();
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(() => (window as any).load_scene("task43-large"));
    const reopened = await snapshotCount(page);
    const reopenMs = Date.now() - reopenStart;
    expect(reopened).toBe(2000);
    log43("h006-large2000", { loadMs, editMs, saveMs, reopenMs, reopened });
  });

  test("10k entities: load/snapshot/edit/save/reopen + hierarchy depth replica", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const scene10k = largeSceneJson(10_000);
    const load1 = await page.evaluate((scene) => {
      const t0 = performance.now();
      (window as any).load_scene_json(JSON.stringify(scene));
      return performance.now() - t0;
    }, scene10k);
    const count1 = await snapshotCount(page);
    const load2 = await page.evaluate((scene) => {
      const t0 = performance.now();
      (window as any).load_scene_json(JSON.stringify(scene));
      return performance.now() - t0;
    }, scene10k);
    const snap = await page.evaluate(() => {
      const t0 = performance.now();
      const n = JSON.parse((window as any).get_scene_snapshot()).entities.length;
      return { ms: performance.now() - t0, n };
    });
    const editMs = await page.evaluate(() => {
      const t0 = performance.now();
      (window as any).dispatch_command(
        JSON.stringify({
          command: {
            type: "RenameEntity",
            entity_id: "task43_e5000",
            new_name: "Renamed5000",
          },
          metadata: { authorship: "task43", timestamp: 0 },
        }),
      );
      return performance.now() - t0;
    });
    // OPFS save of 10k entities; in-page race guard so a hang is recorded
    // as a measurement (saveTimedOut) instead of killing the whole test.
    const save = await page.evaluate(async () => {
      const t0 = performance.now();
      const raced = await Promise.race([
        (async () => {
          await (window as any).save_scene("task43-10k");
          return "done";
        })(),
        new Promise<string>((r) => setTimeout(() => r("timeout150s"), 150_000)),
      ]);
      return { ms: performance.now() - t0, outcome: raced };
    });
    let reopenMs: number | null = null;
    let reopened: number | null = null;
    if (save.outcome === "done") {
      const reopenStart = Date.now();
      await page.reload();
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.evaluate(() => (window as any).load_scene("task43-10k"));
      reopened = await snapshotCount(page);
      reopenMs = Date.now() - reopenStart;
    }
    // Hierarchy depth replica (TASK-33 method): legacy linear find vs
    // indexed map (production class since TASK-29 hierarchy-index.ts).
    const hier = await page.evaluate(() => {
      const make = (n: number, branching: number) =>
        Array.from({ length: n }, (_, i) => ({
          id: `e_${i}`,
          parent:
            i === 0 ? null : branching === 0 ? `e_${i - 1}` : `e_${Math.floor((i - 1) / branching)}`,
        }));
      const linear = (all: ReturnType<typeof make>) => {
        let sum = 0;
        for (const e of all) {
          let cur: string | null = e.parent;
          while (cur) {
            const p = all.find((x) => x.id === cur);
            if (!p) break;
            sum += 1;
            cur = p.parent;
          }
        }
        return sum;
      };
      const indexed = (all: ReturnType<typeof make>) => {
        const idx = new Map(all.map((e, i) => [e.id, i]));
        const parentIdx = all.map((e) => (e.parent ? idx.get(e.parent) : undefined));
        let sum = 0;
        for (let s = 0; s < all.length; s++) {
          let cur = parentIdx[s];
          while (cur !== undefined) {
            sum += 1;
            cur = parentIdx[cur];
          }
        }
        return sum;
      };
      const bench = (fn: () => number, reps: number) => {
        const times: number[] = [];
        let checksum = 0;
        for (let i = 0; i < reps; i++) {
          const t0 = performance.now();
          checksum = fn();
          times.push(performance.now() - t0);
        }
        times.sort((a, b) => a - b);
        return { p50: times[Math.floor(times.length / 2)], reps, checksum };
      };
      const hier10k = make(10_000, 4);
      return {
        hier10kLinearReplica: bench(() => linear(hier10k), 3),
        hier10kIndexedReplica: bench(() => indexed(hier10k), 15),
      };
    });
    expect(count1).toBe(10_000);
    expect(snap.n).toBe(10_000);
    log43("entities10k", {
      loadMs1: load1,
      loadMs2Warm: load2,
      snapshotMs: snap.ms,
      editRenameMs: editMs,
      saveMs: save.ms,
      saveOutcome: save.outcome,
      reopenMs,
      reopenedCount: reopened,
      ...hier,
    });
  });

  test("tile level: paint/erase 200 cells (G6 P2 method, ok/err counted)", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto("/");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const prebuilt = await page.evaluate(async () => {
      const createSceneAsset = (window as any).create_scene_asset;
      if (typeof createSceneAsset !== "function") {
        return { ok: false as const, reason: "missing-bridge" };
      }
      const raw = await createSceneAsset("task43-tile-scene", "actor");
      if (typeof raw !== "string") {
        return { ok: false as const, reason: "create returned no JSON" };
      }
      try {
        const entry = JSON.parse(raw) as { asset_id?: string };
        if (!entry.asset_id) {
          return { ok: false as const, reason: "no asset_id in JSON" };
        }
        return { ok: true as const, ref: entry.asset_id };
      } catch {
        return { ok: false as const, reason: "JSON parse failed" };
      }
    });
    test.skip(!prebuilt.ok, `scene-asset bridge unavailable: ${prebuilt.reason ?? "unknown"}`);
    const CELLS = 200;
    const runLoop = async (op: "paint" | "erase") => {
      let ok = 0;
      let err = 0;
      const start = Date.now();
      for (let i = 0; i < CELLS; i++) {
        const x = i % 100;
        const y = Math.floor(i / 100);
        try {
          const r = await page.evaluate(
            ([sceneRef, x, y, op]) => {
              const fn =
                op === "paint" ? (window as any).paint_tile : (window as any).erase_tile;
              return op === "paint"
                ? fn(sceneRef, "ground", x, y, "tileset-task43", 1)
                : fn(sceneRef, "ground", x, y);
            },
            [prebuilt.ref, x, y, op],
          );
          const s = typeof r === "string" ? r : "";
          if (/err|not found|fail/i.test(s)) err++;
          else ok++;
        } catch {
          err++;
        }
      }
      return { ms: Date.now() - start, ok, err };
    };
    const paint = await runLoop("paint");
    const erase = await runLoop("erase");
    log43("tile200", {
      paintMs: paint.ms,
      paintOk: paint.ok,
      paintErr: paint.err,
      paintMsPerCell: paint.ms / CELLS,
      eraseMs: erase.ms,
      eraseOk: erase.ok,
      eraseErr: erase.err,
      eraseMsPerCell: erase.ms / CELLS,
    });
    expect(paint.ms + erase.ms).toBeGreaterThan(0);
  });

  test("logic graph: H0.06 create/open + dispatch percentiles (G6 P5 method)", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto("/");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const timings = await page.evaluate(async () => {
      const t: Record<string, number | string> = {};
      let t0 = performance.now();
      await (window as any).create_logic_graph_asset("task43_graph", "graphs/task43");
      t.createMs = performance.now() - t0;
      t0 = performance.now();
      await (window as any).open_logic_graph_asset("task43_graph");
      t.openMs = performance.now() - t0;
      t0 = performance.now();
      const graph = await (window as any).get_logic_graph();
      t.getMs = performance.now() - t0;
      t.graphKind = typeof graph === "string" ? "json" : typeof graph;
      const dispatch = (window as any).dispatch_logic_command;
      for (let i = 0; i < 100; i++) {
        await dispatch(
          JSON.stringify({
            type: "AddNode",
            node_id: `n${i.toString().padStart(4, "0")}`,
            role: "actuator",
            node_type_id: "transform.translate",
            field_values: { x: i, y: i % 20 },
            controller_id: null,
          }),
        );
      }
      return t;
    });
    const cmdJson = JSON.stringify({
      type: "SetNodeField",
      node_id: "n0000",
      field_path: ["x"],
      value: 0,
    });
    const samples: number[] = [];
    for (let i = 0; i < 50; i++) {
      const s = Date.now();
      await page.evaluate(
        (cmd) => (window as any).dispatch_logic_command(cmd),
        cmdJson,
      );
      samples.push(Date.now() - s);
    }
    log43("logicGraph", { ...timings, dispatch50: pct(samples) });
    expect(samples.length).toBe(50);
  });

  test("OPFS repeated reload: hydrate time + correctness spot-checks x3", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(async () => {
      (window as any).load_scene_json(JSON.stringify({
        version: "1",
        scene_id: "task43-persist",
        name: "Task43 Persist",
        entities: [],
      }));
      for (let i = 0; i < 3; i++) {
        (window as any).dispatch_command(
          JSON.stringify({
            command: {
              type: "CreateEntity",
              id: `task43_persist_e${i}`,
              name: `Persist${i}`,
              components: [
                { type_id: "editor.Name", values: { name: `Persist${i}` } },
              ],
            },
            metadata: { authorship: "task43", timestamp: 0 },
          }),
        );
      }
      (window as any).dispatch_command(
        JSON.stringify({
          command: {
            type: "RenameEntity",
            entity_id: "task43_persist_e1",
            new_name: "PersistedName",
          },
          metadata: { authorship: "task43", timestamp: 0 },
        }),
      );
      await (window as any).save_scene("task43-persist");
    });
    const reloads: Array<Record<string, unknown>> = [];
    for (let i = 0; i < 3; i++) {
      const start = Date.now();
      await page.reload();
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      const lockedMs = Date.now() - start;
      await page.evaluate(() => (window as any).load_scene("task43-persist"));
      const spot = await page.evaluate(() => {
        const snap = JSON.parse((window as any).get_scene_snapshot());
        const found = (snap.entities ?? []).find(
          (e: any) => e.id === "task43_persist_e1",
        );
        return {
          count: snap.entities.length,
          renamed:
            found?.name === "PersistedName" ||
            JSON.stringify(found ?? "").includes("PersistedName"),
          foundKeys: found ? Object.keys(found).slice(0, 6) : [],
        };
      });
      reloads.push({ reload: i + 1, readyMs: lockedMs, totalMs: Date.now() - start, ...spot });
      expect(spot.count).toBe(3);
      expect(spot.renamed).toBe(true);
    }
    log43("opfsReloadRepeat", {
      reloads,
      readyPct: pct(reloads.map((r) => r.readyMs as number)),
    });
  });
});
