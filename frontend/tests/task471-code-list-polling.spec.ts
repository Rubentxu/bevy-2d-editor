/**
 * TASK-471 — Keep the last known source list on failure; stop the
 * poll while hidden/unmounted.
 *
 * AC1 (GUI layer): a failed list read whose message contains
 * "source" must not look like an empty folder — the last known list
 * stays rendered with an error banner, and a later successful poll
 * clears the banner (recovery). A genuinely empty folder shows
 * "No source files yet" with no banner.
 * AC2 (aggregate GUI witness): while the document is hidden, no
 * list queries are issued at all; on return the poll resumes. The
 * exact timer/query counts (zero timers after hide/unmount during
 * a read, exactly one read on return) are proven at the controller
 * layer with a fake clock in
 * `src/hooks/code-file-list-controller.test.ts` — several hook
 * instances poll in the live app, so per-instance counts are not
 * observable from the browser; this spec proves the user-visible
 * behaviour through the same `__editorTest__` binding seam
 * TASK-470 used.
 * AC3 is covered at the controller layer (coalesced invalidation);
 * here create still updates the list immediately in real time.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FAILURE = "TASK471 source list unavailable";

async function bootstrap(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(async () => {
    const w = window as any;
    try {
      await w.__editorTest__.load_project();
    } catch {
      w.__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "default",
          name: "Default Scene",
          entities: [],
        }),
      );
      await w.__editorTest__.save_scene("default");
      await w.__editorTest__.load_project();
    }
  });
  await page.waitForTimeout(600);
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
    timeout: 15_000,
  });
}

async function createViaDialog(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "+ New File" }).click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

/** Create a file with saved content; leaves it clean, active, listed. */
async function makeSavedFile(
  page: Page,
  name: string,
  text: string,
): Promise<void> {
  await createViaDialog(page, name);
  await expect(page.locator(".cm-content")).toBeEmpty({ timeout: 10_000 });
  await page.locator(".cm-content").click();
  await page.keyboard.type(text);
  await page.keyboard.press("Control+s");
  await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
  await expect(
    page.locator(`[data-testid="code-editor"] span[title="${name}"]`).first(),
  ).toBeVisible({ timeout: 10_000 });
}

// ── list_source_files seam: counting + fail switch ────────────────────

async function stubList(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t471OrigList = t.list_source_files;
    w.__t471Mode = "real";
    w.__t471Calls = 0;
    t.list_source_files = () => {
      w.__t471Calls++;
      if (w.__t471Mode === "fail") {
        return Promise.resolve(
          JSON.stringify({ ok: false, error: "TASK471 source list unavailable" }),
        );
      }
      return w.__t471OrigList();
    };
  });
}

async function setListMode(page: Page, mode: "real" | "fail"): Promise<void> {
  await page.evaluate((m) => {
    (window as any).__t471Mode = m;
  }, mode);
}

async function listCallCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t471Calls ?? 0);
}

async function restoreList(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t471OrigList) w.__editorTest__.list_source_files = w.__t471OrigList;
  });
}

const banner = (page: Page) => page.locator('[data-testid="code-list-error"]');
const fileRow = (page: Page, name: string) =>
  page.locator(`[data-testid="code-editor"] span[title="${name}"]`).first();

test.describe("TASK-471 code list failure and polling stop", { tag: ["@domain"] }, () => {
  let pageErrors: string[];

  test.beforeEach(async ({ page }) => {
    pageErrors = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootstrap(page);
    await stubList(page);
  });

  test.afterEach(async ({ page }) => {
    await restoreList(page).catch(() => undefined);
  });

  function expectNoUnhandled(): void {
    const bad = pageErrors.filter((m) => /unhandled/i.test(m));
    expect(bad, `unhandled page errors: ${bad.join(" | ")}`).toEqual([]);
  }

  test("AC1: a failed list read keeps the last known list with an error banner, then recovers", async ({
    page,
  }) => {
    await makeSavedFile(page, "a471.rs", "// alpha471");

    await setListMode(page, "fail");
    // The next poll (1s cadence with a non-empty list) fails with a
    // "source"-bearing message: banner appears, list stays.
    await expect(banner(page)).toBeVisible({ timeout: 15_000 });
    await expect(banner(page)).toContainText(FAILURE);
    await expect(fileRow(page, "a471.rs")).toBeVisible();
    await expect(page.getByText("No source files yet")).toBeHidden();

    await setListMode(page, "real");
    await expect(banner(page)).toBeHidden({ timeout: 15_000 });
    await expect(fileRow(page, "a471.rs")).toBeVisible();
    expectNoUnhandled();
  });

  test("AC1: a genuinely empty folder is distinct from a failed read", async ({
    page,
  }) => {
    // Fresh context: sources/ is empty and the read succeeds.
    await expect(page.getByText("No source files yet")).toBeVisible({
      timeout: 15_000,
    });
    await expect(banner(page)).toBeHidden();

    await setListMode(page, "fail");
    await expect(banner(page)).toBeVisible({ timeout: 15_000 });
    await expect(banner(page)).toContainText(FAILURE);
    await expect(page.getByText("No source files yet")).toBeHidden();
    await expect(page.getByText("Source file list unavailable")).toBeVisible();

    await setListMode(page, "real");
    await expect(banner(page)).toBeHidden({ timeout: 15_000 });
    await expect(page.getByText("No source files yet")).toBeVisible({
      timeout: 15_000,
    });
    expectNoUnhandled();
  });

  test("AC2: hiding the document stops list queries; showing resumes them", async ({
    page,
  }) => {
    await makeSavedFile(page, "a471.rs", "// alpha471");

    // Polling is alive: the aggregate call count grows on its own
    // (all mounted hook instances share this seam).
    const before = await listCallCount(page);
    await expect
      .poll(() => listCallCount(page), { timeout: 10_000 })
      .toBeGreaterThan(before);

    await page.evaluate(() => {
      const w = window as any;
      let state = "hidden";
      Object.defineProperty(document, "visibilityState", {
        configurable: true,
        get: () => state,
      });
      w.__t471SetVis = (v: string) => {
        state = v;
        document.dispatchEvent(new Event("visibilitychange"));
      };
      w.__t471SetVis("hidden");
    });
    // Let any already in-flight read settle while hidden: it must
    // not reschedule a poll.
    await page.waitForTimeout(600);
    const hiddenCount = await listCallCount(page);
    await page.waitForTimeout(2600);
    expect(
      await listCallCount(page),
      "no list queries while hidden (zero live poll timers)",
    ).toBe(hiddenCount);

    await page.evaluate(() => (window as any).__t471SetVis("visible"));
    await expect
      .poll(() => listCallCount(page), { timeout: 10_000 })
      .toBeGreaterThan(hiddenCount);
    expectNoUnhandled();
  });
});
