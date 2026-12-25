import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task53-scene-refresh (TASK-53, clave A05) — continuous full-scene
 * refresh measurement + revision-based invalidation.
 *
 * Before (d8d889e): `useSceneState` polled `get_scene_snapshot()`
 * every 500 ms and called `setScene` with a fresh object even when
 * nothing changed, so idle editors re-serialized, re-parsed and
 * re-indexed the whole scene ~20x per 10 s (hierarchy index keys on
 * scene identity).
 *
 * Probe (both phases): wrap `window.__editorTest__.get_scene_snapshot` (and
 * `get_scene_revision` when present) counting calls, serialized
 * bytes and accumulated WASM call ms over a 10 s idle window, on
 * scenes seeded bridge-direct via `load_scene_json` with 100 and
 * 10k entities. Each measurement logs one `TASK53[<name>] {json}`.
 *
 * Run BEFORE with TASK53_PHASE=before (asserts the old poll is
 * observable); default phase asserts the AFTER contract: zero
 * snapshot calls while idle, snapshot only on revision change,
 * external bridge-direct load/create/rename/undo still reflected.
 *
 * Config: playwright.task53.config.ts (port 5213).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const PHASE = process.env.TASK53_PHASE ?? "after";
const IDLE_MS = 10_000;

function log53(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK53[${name}] ` + JSON.stringify(data));
}

async function bootToBrowser(page: Page): Promise<void> {
  // Double-goto: the first load absorbs the vite wasm-pack plugin's
  // build-triggered reload so state installed afterwards survives.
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
      typeof (window as any).__editorTest__.dispatch_command === "function" &&
      typeof (window as any).__editorTest__.undo === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(2000);
}

async function seedScene(
  page: Page,
  count: number,
  sceneId: string,
): Promise<void> {
  await page.evaluate(
    ([n, id]) => {
      const entities = Array.from({ length: n as number }, (_, i) => ({
        id: `e${i}`,
        name: `Entity${i}`,
        components: [
          { type_id: "editor.Name", values: { name: `Entity${i}` } },
          {
            type_id: "editor.Transform2D",
            values: {
              translation: { x: (i % 100) * 10, y: Math.floor(i / 100) * 10 },
              rotation: 0,
              scale: { x: 1, y: 1 },
            },
          },
        ],
      }));
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: id as string,
          name: id as string,
          entities,
        }),
      );
    },
    [count, sceneId] as const,
  );
}

interface IdleCounts {
  snapCalls: number;
  snapBytes: number;
  snapMs: number;
  revCalls: number;
  revBytes: number;
  longtaskMs: number;
  longtaskCount: number;
  longtaskAvailable: boolean;
}

async function installProbe(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const fresh = (): IdleCounts => ({
      snapCalls: 0,
      snapBytes: 0,
      snapMs: 0,
      revCalls: 0,
      revBytes: 0,
      longtaskMs: 0,
      longtaskCount: 0,
      longtaskAvailable: false,
    });
    w.__t53 = fresh();
    const origSnap = (w as any).__editorTest__.get_scene_snapshot.bind(w);
    (w as any).__editorTest__.get_scene_snapshot = (...args: unknown[]) => {
      const t0 = performance.now();
      const r = origSnap(...args);
      w.__t53.snapCalls++;
      w.__t53.snapMs += performance.now() - t0;
      if (typeof r === "string") w.__t53.snapBytes += r.length;
      else if (r != null) w.__t53.snapBytes += JSON.stringify(r).length;
      return r;
    };
    if (typeof (w as any).__editorTest__.get_scene_revision === "function") {
      const origRev = (w as any).__editorTest__.get_scene_revision.bind(w);
      (w as any).__editorTest__.get_scene_revision = (...args: unknown[]) => {
        const r = origRev(...args);
        w.__t53.revCalls++;
        w.__t53.revBytes += typeof r === "string" ? r.length : 0;
        return r;
      };
    }
    try {
      const po = new PerformanceObserver((list) => {
        for (const e of list.getEntries()) {
          w.__t53.longtaskCount++;
          w.__t53.longtaskMs += e.duration;
        }
      });
      po.observe({ entryTypes: ["longtask"] });
      w.__t53.longtaskAvailable = true;
      w.__t53Observer = po;
    } catch {
      w.__t53.longtaskAvailable = false;
    }
    w.__t53Reset = () => {
      const lt = w.__t53.longtaskAvailable;
      w.__t53 = fresh();
      w.__t53.longtaskAvailable = lt;
    };
  });
}

async function measureIdle(page: Page, label: string): Promise<IdleCounts> {
  await page.evaluate(() => (window as any).__t53Reset());
  await page.waitForTimeout(IDLE_MS);
  const counts = (await page.evaluate(
    () => (window as any).__t53,
  )) as IdleCounts;
  log53(label, {
    phase: PHASE,
    windowMs: IDLE_MS,
    snapCalls: counts.snapCalls,
    snapBytes: counts.snapBytes,
    bytesPerSnapCall:
      counts.snapCalls > 0
        ? Math.round(counts.snapBytes / counts.snapCalls)
        : 0,
    snapMsTotal: Math.round(counts.snapMs),
    revCalls: counts.revCalls,
    revBytes: counts.revBytes,
    longtaskMs: Math.round(counts.longtaskMs),
    longtaskCount: counts.longtaskCount,
    longtaskAvailable: counts.longtaskAvailable,
  });
  return counts;
}

function dispatchEnvelope(command: Record<string, unknown>): string {
  return JSON.stringify({
    command,
    metadata: { authorship: "task53", timestamp: 0 },
  });
}

test.describe("TASK-53 scene refresh: measure + revision invalidation", () => {
  test("idle 100 entities: snapshot calls/bytes over 10s", async ({ page }) => {
    test.setTimeout(300_000);
    await bootToBrowser(page);
    await seedScene(page, 100, "t53-idle-100");
    await page.waitForTimeout(2500);
    await expect(
      page.locator('[data-testid="hierarchy-entity-e0"]'),
    ).toBeVisible({
      timeout: 15_000,
    });
    await installProbe(page);
    const counts = await measureIdle(page, "idle-100");
    if (PHASE === "before") {
      // Characterization: the old 500 ms full-snapshot poll is observable.
      expect(counts.snapCalls).toBeGreaterThanOrEqual(10);
      expect(counts.snapBytes).toBeGreaterThan(0);
    } else {
      expect(counts.snapCalls).toBeLessThanOrEqual(1);
      expect(counts.revCalls).toBeLessThanOrEqual(6);
    }
  });

  test("idle 10k entities + rename interaction latency", async ({ page }) => {
    test.setTimeout(300_000);
    await bootToBrowser(page);
    await seedScene(page, 10_000, "t53-idle-10k");
    await page.waitForTimeout(4000);
    await expect(
      page.locator('[data-testid="hierarchy-entity-e0"]'),
    ).toBeVisible({
      timeout: 30_000,
    });
    await installProbe(page);
    const counts = await measureIdle(page, "idle-10k");
    if (PHASE === "before") {
      expect(counts.snapCalls).toBeGreaterThanOrEqual(10);
      expect(counts.snapBytes).toBeGreaterThan(1_000_000);
    } else {
      expect(counts.snapCalls).toBeLessThanOrEqual(1);
      expect(counts.revCalls).toBeLessThanOrEqual(6);
    }

    // Interaction: bridge-direct rename of the first (mounted) row.
    const t0 = Date.now();
    await page.evaluate(
      (env) => (window as any).__editorTest__.dispatch_command(env),
      dispatchEnvelope({
        type: "RenameEntity",
        entity_id: "e0",
        new_name: "RenamedZero",
      }),
    );
    await page.waitForFunction(
      () =>
        document
          .querySelector('[data-testid="hierarchy-entity-e0"]')
          ?.textContent?.includes("RenamedZero") ?? false,
      { timeout: 15_000 },
    );
    log53("rename-latency-10k", { phase: PHASE, elapsedMs: Date.now() - t0 });
  });

  test("UAT: external load/create/rename/undo + two rapid changes", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await bootToBrowser(page);

    // Cargar (external, bridge-direct load_scene_json): vista refleja.
    await page.evaluate(() => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "t53-uat",
          name: "t53-uat",
          entities: [
            { id: "t53a", name: "Alpha", components: [] },
            { id: "t53b", name: "Beta", components: [] },
            { id: "t53c", name: "Gamma", components: [] },
          ],
        }),
      );
    });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53a"]'),
    ).toContainText("Alpha", { timeout: 15_000 });

    const revOf = () =>
      page.evaluate(() => {
        const w = window as any;
        return typeof (w as any).__editorTest__.get_scene_revision === "function"
          ? String((w as any).__editorTest__.get_scene_revision())
          : null;
      });
    const revAfterLoad = await revOf();

    // Crear (bridge-direct dispatch): vista refleja sin refresh manual.
    await page.evaluate(
      (env) => (window as any).__editorTest__.dispatch_command(env),
      dispatchEnvelope({
        type: "CreateEntity",
        id: "t53d",
        name: "Delta",
        components: [],
      }),
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53d"]'),
    ).toContainText("Delta", { timeout: 15_000 });
    const revAfterCreate = await revOf();

    // Renombrar (bridge-direct): la fila muestra el nombre nuevo.
    const tRename = Date.now();
    await page.evaluate(
      (env) => (window as any).__editorTest__.dispatch_command(env),
      dispatchEnvelope({
        type: "RenameEntity",
        entity_id: "t53d",
        new_name: "DeltaRenamed",
      }),
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53d"]'),
    ).toContainText("DeltaRenamed", { timeout: 15_000 });
    log53("rename-latency-uat", {
      phase: PHASE,
      elapsedMs: Date.now() - tRename,
    });

    // Undo bridge-direct: rename revierte y el create desaparece.
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53d"]'),
    ).toContainText("Delta", { timeout: 15_000 });
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53d"]'),
    ).toBeHidden({
      timeout: 15_000,
    });

    // Dos cambios rapidos bridge-direct + focus: sin eventos perdidos.
    await page.evaluate(
      (envs) => {
        const w = window as any;
        void (w as any).__editorTest__.dispatch_command(envs[0]);
        void (w as any).__editorTest__.dispatch_command(envs[1]);
      },
      [
        dispatchEnvelope({
          type: "CreateEntity",
          id: "t53e",
          name: "Epsilon",
          components: [],
        }),
        dispatchEnvelope({
          type: "CreateEntity",
          id: "t53f",
          name: "Zeta",
          components: [],
        }),
      ],
    );
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53e"]'),
    ).toContainText("Epsilon", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53f"]'),
    ).toContainText("Zeta", { timeout: 15_000 });
    const revAfterRapid = await revOf();
    log53("uat-revisions", {
      phase: PHASE,
      revAfterLoad,
      revAfterCreate,
      revAfterRapid,
    });
    if (PHASE !== "before") {
      expect(revAfterLoad).not.toBeNull();
      expect(revAfterCreate).not.toBe(revAfterLoad);
      expect(revAfterRapid).not.toBe(revAfterCreate);
    }

    // Init: tras reload completo, cargar una escena externa se refleja.
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () => typeof (window as any).__editorTest__.load_scene_json === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(() => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "t53-uat-reload",
          name: "t53-uat-reload",
          entities: [{ id: "t53r", name: "Reloaded", components: [] }],
        }),
      );
    });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t53r"]'),
    ).toContainText("Reloaded", { timeout: 15_000 });
  });
});
