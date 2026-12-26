/**
 * TASK-476 — browser proof on the virtualized hierarchy tree (AC3).
 *
 * Harness: the TASK-36 panel-only harness with `shape=chain`
 * (e0 root, e{i} parent e{i-1}) at n=2000 — the deep case where the
 * pre-change search walked every ancestor of every match. Asserts,
 * through the real virtualized panel:
 * - filtering with total match ("entity") keeps all 2000 rows
 *   reachable by scrolling, deepest row last;
 * - filtering by "needle" keeps the match with its full ancestor
 *   chain (deepest row mounted at the bottom of the scroll zone);
 * - selection lands on the deepest row and survives clearing the
 *   search (limpieza) while scrolling away and back.
 *
 * Interaction timing (AC3: measure before announcing milliseconds):
 * each sample sets the search input via the native setter + `input`
 * event, then waits until the mounted-row count is stable across
 * polls; the median of 3 samples is logged as TASK476_MEASURE.
 * Run with TASK476_PHASE=before on the pre-change code and
 * TASK476_PHASE=after on the changed code; compare the two logged
 * medians. Hard asserts here are hang-catchers only.
 *
 * Run (own vite port 53176; never the shared :5173):
 *   npx playwright test tests/task476-hierarchy-virtualized-search.spec.ts \
 *     --config=playwright.task476.config.ts
 */
import { test, expect, type Page } from "@playwright/test";

// No @types/node in this repo (the TASK-36 spec reads `process.env`
// the same way); declare the one global used here so the strict
// tsc gate over this file stays green.
declare const process: { env: Record<string, string | undefined> };

const N = 2000;
const LAST_ID = `e${N - 1}`;
const HARNESS = `/tests/task36-harness.html?n=${N}&shape=chain`;

/** Scroll the hierarchy zone so row `index` is mounted. */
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
    page.locator(`[data-testid="hierarchy-entity-e${index}"]`),
  ).toBeAttached({ timeout: 15_000 });
}

/**
 * In-page search interaction latency: set the query, wait until the
 * mounted-row count stops changing (React committed + settled).
 * Returns -1 on timeout (hang-catcher territory).
 */
async function measureSearchSettleMs(page: Page, value: string): Promise<number> {
  return page.evaluate(async (v: string) => {
    const input = document.querySelector(
      '[data-testid="hierarchy-search"]',
    ) as HTMLInputElement;
    const setter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!;
    const t0 = performance.now();
    setter.call(input, v);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    let last = -1;
    let stablePolls = 0;
    return await new Promise<number>((resolve) => {
      const timer = setInterval(() => {
        const panel = document.querySelector('[data-testid="hierarchy-panel"]');
        const count =
          panel?.querySelectorAll('[data-testid^="hierarchy-entity-"]').length ??
          -1;
        if (count === last) {
          stablePolls += 1;
        } else {
          stablePolls = 0;
          last = count;
        }
        if (stablePolls >= 3) {
          clearInterval(timer);
          resolve(performance.now() - t0);
        }
      }, 16);
      setTimeout(() => {
        clearInterval(timer);
        resolve(-1);
      }, 15_000);
    });
  }, value);
}

function median(values: number[]): number {
  const sorted = [...values].filter((v) => v > 0).sort((a, b) => a - b);
  if (sorted.length === 0) return -1;
  return sorted[Math.floor(sorted.length / 2)];
}

test.describe("TASK-476 virtualized search cutoff (browser)", { tag: ["@domain"] }, () => {
  test("filter, clear and selection on a 2000-deep virtualized chain", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    await page.goto(HARNESS);
    await page.waitForFunction(
      () => (window as any).__task36?.mountMs != null,
      undefined,
      { timeout: 60_000 },
    );
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toBeVisible();
    // Virtualized: the deepest row is not mounted at the top.
    await expect(page.locator(`[data-testid="hierarchy-entity-${LAST_ID}"]`)).toHaveCount(0);

    // Interaction measurement: total-match filter "entity" (3 samples,
    // clearing between). Logged, not asserted tight (hang-catchers only).
    const phase = process.env.TASK476_PHASE ?? "run";
    const samples: number[] = [];
    for (let k = 0; k < 3; k += 1) {
      samples.push(await measureSearchSettleMs(page, "entity"));
      await measureSearchSettleMs(page, "");
    }
    const record = {
      phase,
      entities: N,
      shape: "chain",
      query: "entity",
      samplesMs: samples,
      medianMs: median(samples),
      timestamp: new Date().toISOString(),
    };
    // eslint-disable-next-line no-console
    console.log(`TASK476_MEASURE ${JSON.stringify(record)}`);
    expect(median(samples)).toBeGreaterThan(0);

    const search = page.locator('[data-testid="hierarchy-search"]');
    await search.fill("entity");
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toBeVisible();
    // Total match: deepest row reachable at the bottom of the zone.
    await scrollToIndex(page, N - 1);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${LAST_ID}"]`),
    ).toBeAttached();

    // Selection on the deepest filtered row, via a real DOM click.
    await page.evaluate((id: string) => {
      (document.querySelector(
        `[data-testid="hierarchy-entity-${id}"]`,
      ) as HTMLElement).click();
    }, LAST_ID);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${LAST_ID}"]`),
    ).toHaveClass(/selected/);

    // Needle filter: match + all 1999 ancestors stay reachable.
    await search.fill("needle");
    await scrollToIndex(page, N - 1);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${LAST_ID}"]`),
    ).toBeAttached();
    await scrollToIndex(page, 0);
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toBeAttached();

    // Clearing restores the full list; selection survives the round trip.
    await search.fill("");
    await expect(page.locator('[data-testid="hierarchy-entity-e0"]')).toBeVisible();
    await scrollToIndex(page, N - 1);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${LAST_ID}"]`),
    ).toHaveClass(/selected/);
  });
});
