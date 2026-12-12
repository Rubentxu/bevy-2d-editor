/**
 * TASK-36 — hierarchy virtualization gate (H7.04).
 *
 * Condition (AC1): virtualize ONLY if the post-TASK-29 panel misses
 * the measured interaction budget at 10k entities. TASK-33 measured
 * the index algorithm (98.8 ms legacy vs 1.8 ms indexed, Chromium,
 * depth computation) but never the full React render of 10k rows —
 * that render/interaction cost is measured here, BEFORE any change,
 * with the same harness used after (AC3 before/after).
 *
 * Harness: `task36-harness.html` mounts ONLY HierarchyPanel with a
 * synthetic 10k scene (100 roots x 100). It needs no WASM build, so
 * the numbers isolate panel cost (render, scroll, select, DOM size)
 * from engine snapshot cost. CPU throttling: Chromium CDP
 * `Emulation.setCPUThrottlingRate` at 4x (availability recorded in
 * the measurement JSON), approximating a low-end laptop.
 *
 * Budget definition (from the measurement setup, AC3 spirit): a
 * 16.7 ms frame budget makes >100 ms interaction-to-paint feel
 * sluggish and >200 ms violate "good" INP. Verdict thresholds for
 * the 10k scene under 4x throttle: select/scroll/search latency
 * p50 <= 100 ms and mounted rows far below 10k (DOM nodes measured
 * and recorded). The hard asserts below are hang-catchers only
 * (5 s); the verdict numbers live in
 * `task36-virtualization-results.md` next to this spec.
 *
 * Run (isolated-port config; the shared domain config reuses
 * whatever answers on 5173, which collides across concurrent
 * task worktrees):
 *   ./node_modules/.bin/playwright test \
 *     --config=tests/task36.playwright.config.ts
 * Before/after capture:
 *   TASK36_PHASE=before ... -g "budget measurement"
 * Numbers + verdict: task36-virtualization-results.md (next to
 * this spec).
 */
import { test, expect, type Page } from "@playwright/test";
import { writeFileSync } from "fs";
import { join } from "path";

const N = 10_000;
const MID_ID = "e5000";
const MID_INDEX = 5000;
const NEEDLE_ID = "e9999"; // named "Needle Deep Entity" in harness
const HARNESS = `/tests/task36-harness.html?n=${N}&shape=tree`;

interface DomStats {
  panelNodes: number;
  mountedRows: number;
}

async function domStats(page: Page): Promise<DomStats> {
  return page.evaluate(() => {
    const panel = document.querySelector('[data-testid="hierarchy-panel"]');
    return {
      panelNodes: panel?.querySelectorAll("*").length ?? -1,
      mountedRows:
        panel?.querySelectorAll('[data-testid^="hierarchy-entity-"]')
          .length ?? -1,
    };
  });
}

/**
 * JS heap via CDP Performance metrics. `performance.memory` is not
 * exposed in the headless shell, so CDP is the honest proxy
 * (JSHeapUsedSize, bytes). Returns -1 when unavailable.
 */
async function heapBytes(page: Page): Promise<number> {
  try {
    const session = await page.context().newCDPSession(page);
    await session.send("Performance.enable");
    const { metrics } = await session.send("Performance.getMetrics");
    const heap = metrics.find((m) => m.name === "JSHeapUsedSize");
    return heap ? heap.value : -1;
  } catch {
    return -1;
  }
}

async function setCpuThrottle(page: Page, rate: number): Promise<boolean> {
  try {
    const session = await page.context().newCDPSession(page);
    await session.send("Emulation.setCPUThrottlingRate", { rate });
    return true;
  } catch {
    return false;
  }
}

/** Scroll the hierarchy zone so row `index` is mounted and visible. */
async function scrollToIndex(page: Page, index: number): Promise<void> {
  await page.evaluate(async (idx: number) => {
    const zone = document.querySelector(".hierarchy-root-zone") as HTMLElement;
    const first = zone.querySelector(
      '[data-testid^="hierarchy-entity-"]',
    ) as HTMLElement;
    const rowH = first.getBoundingClientRect().height;
    zone.scrollTop = idx * rowH;
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
  }, index);
  await expect(
    page.locator(
      `[data-testid="hierarchy-entity-${index === MID_INDEX ? MID_ID : `e${index}`}"]`,
    ),
  ).toBeVisible({ timeout: 15_000 });
}

/** In-page click → .selected latency (handler + React render + paint). */
async function measureSelectMs(page: Page, id: string): Promise<number> {
  return page.evaluate(async (entityId: string) => {
    const el = document.querySelector(
      `[data-testid="hierarchy-entity-${entityId}"]`,
    ) as HTMLElement;
    if (!el) return -2;
    if (el.classList.contains("selected")) return -3;
    const t0 = performance.now();
    const landed = new Promise<number>((resolve) => {
      const mo = new MutationObserver(() => {
        if (el.classList.contains("selected")) {
          mo.disconnect();
          resolve(performance.now() - t0);
        }
      });
      mo.observe(el, { attributes: true, attributeFilter: ["class"] });
      setTimeout(() => {
        mo.disconnect();
        resolve(-1);
      }, 15_000);
    });
    el.click();
    const ms = await landed;
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    return ms;
  }, id);
}

/** In-page scroll-step latency: jump 10 rows, settle over 2 frames. */
async function measureScrollMs(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const zone = document.querySelector(".hierarchy-root-zone") as HTMLElement;
    const first = zone.querySelector(
      '[data-testid^="hierarchy-entity-"]',
    ) as HTMLElement;
    const rowH = first.getBoundingClientRect().height;
    const t0 = performance.now();
    zone.scrollTop += rowH * 10;
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    return performance.now() - t0;
  });
}

/** In-page search latency: type needle, wait for the row to render. */
async function measureSearchMs(page: Page): Promise<number> {
  return page.evaluate(async (needleId: string) => {
    const input = document.querySelector(
      '[data-testid="hierarchy-search"]',
    ) as HTMLInputElement;
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!;
    const t0 = performance.now();
    setter.call(input, "needle");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    const landed = new Promise<number>((resolve) => {
      const check = () => {
        if (document.querySelector(`[data-testid="hierarchy-entity-${needleId}"]`)) {
          resolve(performance.now() - t0);
        } else {
          requestAnimationFrame(check);
        }
      };
      check();
      setTimeout(() => resolve(-1), 15_000);
    });
    return landed;
  }, NEEDLE_ID);
}

function median(values: number[]): number {
  const sorted = [...values].filter((v) => v > 0).sort((a, b) => a - b);
  if (sorted.length === 0) return -1;
  return sorted[Math.floor(sorted.length / 2)];
}

test.describe("TASK-36 hierarchy virtualization gate", { tag: ["@domain"] }, () => {
  test("budget measurement at 10k (before/after comparable)", async ({ page }) => {
    test.setTimeout(240_000);
    const phase = process.env.TASK36_PHASE ?? "run";
    const heapBefore = await (async () => {
      await page.goto(HARNESS);
      await page.waitForFunction(
        () => (window as any).__task36?.mountMs != null,
        undefined,
        { timeout: 60_000 },
      );
      return heapBytes(page);
    })();
    const mountMsUnthrottled = await page.evaluate(
      () => (window as any).__task36.mountMs,
    );
    const statsTop = await domStats(page);

    const throttleAvailable = await setCpuThrottle(page, 4);

    // Scroll to the middle row and time selection (3 samples, median).
    await scrollToIndex(page, MID_INDEX);
    const selectSamples: number[] = [];
    for (const id of [MID_ID, "e5001", MID_ID]) {
      if (id === "e5001") await scrollToIndex(page, MID_INDEX + 1);
      selectSamples.push(await measureSelectMs(page, id));
    }
    const scrollSamples = [
      await measureScrollMs(page),
      await measureScrollMs(page),
      await measureScrollMs(page),
    ];
    const searchMs = await measureSearchMs(page);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${NEEDLE_ID}"]`),
    ).toBeVisible({ timeout: 15_000 });

    // Throttled remount cost (reload under 4x CPU).
    const tReload = Date.now();
    await page.reload();
    await page.waitForFunction(
      () => (window as any).__task36?.mountMs != null,
      undefined,
      { timeout: 60_000 },
    );
    const reloadWallMs = Date.now() - tReload;
    const mountMsThrottled = await page.evaluate(
      () => (window as any).__task36.mountMs,
    );
    const statsAfterReload = await domStats(page);
    await setCpuThrottle(page, 0);
    const heapAfter = await heapBytes(page);

    const record = {
      phase,
      entities: N,
      cpuThrottleRate: throttleAvailable ? 4 : 0,
      cpuThrottleAvailable: throttleAvailable,
      mountMsUnthrottled,
      mountMsThrottled4x: mountMsThrottled,
      reloadWallMsThrottled4x: reloadWallMs,
      selectMsP50Throttled4x: median(selectSamples),
      selectSamples,
      scrollStepMsP50Throttled4x: median(scrollSamples),
      scrollSamples,
      searchMsThrottled4x: searchMs,
      domStatsTop: statsTop,
      domStatsAfterReload: statsAfterReload,
      heapDeltaBytes: heapAfter - heapBefore,
      timestamp: new Date().toISOString(),
    };
    // eslint-disable-next-line no-console
    console.log(`TASK36_MEASURE ${JSON.stringify(record)}`);
    writeFileSync(
      join(process.cwd(), "tests", `task36-measurements-${phase}.json`),
      JSON.stringify(record, null, 2),
    );

    // Correctness (must hold before AND after): selection landed.
    expect(median(selectSamples)).toBeGreaterThan(0);
    expect(searchMs).toBeGreaterThan(0);
    // Hang-catchers only; the budget verdict uses the recorded p50s.
    expect(median(selectSamples)).toBeLessThan(5_000);
    expect(median(scrollSamples)).toBeLessThan(5_000);
  });

  test("keyboard traversal keeps focus and selection across rows", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto(HARNESS);
    await page.waitForFunction(
      () => (window as any).__task36?.mountMs != null,
      undefined,
      { timeout: 60_000 },
    );
    await setCpuThrottle(page, 4);

    // Focus the first row, then drive with real keyboard events.
    await page.locator('[data-testid="hierarchy-entity-e0"]').click();
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toHaveClass(
      /selected/,
    );

    // 70x ArrowDown crosses the initial window edge (overscan ~40 rows
    // max) — focus must follow onto rows that were unmounted at start.
    for (let i = 0; i < 70; i += 1) {
      await page.keyboard.press("ArrowDown");
    }
    await expect
      .poll(
        () =>
          page.evaluate(() => document.activeElement?.getAttribute("data-testid")),
        { timeout: 15_000 },
      )
      .toBe("hierarchy-entity-e70");
    // Selection followed focus, and the focused row is inside the zone.
    await expect(
      page.locator('[data-testid="hierarchy-entity-e70"]'),
    ).toHaveClass(/selected/);
    const focusGeometry = await page.evaluate(() => {
      const zone = document.querySelector(
        ".hierarchy-root-zone",
      ) as HTMLElement;
      const row = document.activeElement as HTMLElement;
      const z = zone.getBoundingClientRect();
      const r = row.getBoundingClientRect();
      return {
        rowTop: r.top,
        rowBottom: r.bottom,
        zoneTop: z.top,
        zoneBottom: z.bottom,
      };
    });
    expect(focusGeometry.rowBottom).toBeLessThanOrEqual(focusGeometry.zoneBottom + 1);
    expect(focusGeometry.rowTop).toBeGreaterThanOrEqual(focusGeometry.zoneTop - 1);

    // ArrowUp moves back; selection follows again.
    await page.keyboard.press("ArrowUp");
    await expect
      .poll(
        () =>
          page.evaluate(() => document.activeElement?.getAttribute("data-testid")),
        { timeout: 15_000 },
      )
      .toBe("hierarchy-entity-e69");
    await expect(
      page.locator('[data-testid="hierarchy-entity-e69"]'),
    ).toHaveClass(/selected/);
    await setCpuThrottle(page, 0);
  });

  test("search at 10k keeps ancestors, depth and order", async ({ page }) => {
    test.setTimeout(240_000);
    await page.goto(HARNESS);
    await page.waitForFunction(
      () => (window as any).__task36?.mountMs != null,
      undefined,
      { timeout: 60_000 },
    );

    await page.locator('[data-testid="hierarchy-search"]').fill("needle");
    const needle = page.locator(`[data-testid="hierarchy-entity-${NEEDLE_ID}"]`);
    await expect(needle).toBeVisible({ timeout: 15_000 });
    // Ancestor root e9900 stays; non-ancestor sibling e9901 is gone.
    await expect(page.locator('[data-testid="hierarchy-entity-e9900"]')).toBeVisible();
    await expect(page.locator('[data-testid="hierarchy-entity-e9901"]')).toHaveCount(0);
    // Depth preserved (needle parent = root e9900 → depth 1 → 24px).
    const padding = await needle.evaluate(
      (el) => (el as HTMLElement).style.paddingLeft,
    );
    expect(padding).toBe("24px");
    // Tree order: root precedes the needle in the DOM.
    const order = await page.evaluate((needleId: string) => {
      const root = document.querySelector('[data-testid="hierarchy-entity-e9900"]');
      const leaf = document.querySelector(`[data-testid="hierarchy-entity-${needleId}"]`);
      return !!root && !!leaf && !!(root.compareDocumentPosition(leaf) & 4);
    }, NEEDLE_ID);
    expect(order).toBe(true);

    // Clearing restores the full list (first row reachable again).
    await page.locator('[data-testid="hierarchy-search"]').fill("");
    await scrollToIndex(page, 0);
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toBeVisible();
  });

  test("selection survives scrolling away and back at 10k", async ({ page }) => {
    test.setTimeout(240_000);
    await page.goto(HARNESS);
    await page.waitForFunction(
      () => (window as any).__task36?.mountMs != null,
      undefined,
      { timeout: 60_000 },
    );
    await scrollToIndex(page, MID_INDEX);
    const ms = await measureSelectMs(page, MID_ID);
    expect(ms).toBeGreaterThan(0);
    await scrollToIndex(page, 0);
    await scrollToIndex(page, MID_INDEX);
    await expect(page.locator(`[data-testid="hierarchy-entity-${MID_ID}"]`)).toHaveClass(
      /selected/,
    );
  });
});
