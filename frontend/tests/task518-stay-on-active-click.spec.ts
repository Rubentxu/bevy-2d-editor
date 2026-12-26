/**
 * TASK-518 — Unified active-draft identity, GUI witness for the
 * stay policy (AC3).
 *
 * Policy: clicking the already-active file A while an open of B
 * is still in flight is an explicit "stay". The hook's
 * keep-active decision supersedes B's pending intention without
 * issuing a read for A; B's late reply is dropped silently —
 * A's draft stays on screen and no diagnostic appears.
 *
 * Reply order is controlled through the DEV `__editorTest__`
 * binding seam (deferred reads), as in TASK-492; everything
 * else is the real app over OPFS. The pure deferred matrix for
 * the underlying identity (diagnostic publish, delete landing,
 * save/delete order) lives in code-file-intent.test.ts; the
 * TASK-469/470/471/492 specs cover the visible journeys.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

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

async function typeInEditor(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.type(text);
}

async function createViaDialog(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "+ New File" }).click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

/** Create a file with saved content; leaves it clean and active. */
async function makeSavedFile(
  page: Page,
  name: string,
  text: string,
): Promise<void> {
  await createViaDialog(page, name);
  await expect(page.locator(".cm-content")).toBeEmpty({ timeout: 10_000 });
  await typeInEditor(page, text);
  await page.keyboard.press("Control+s");
  await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
}

async function clickFile(page: Page, name: string): Promise<void> {
  await page
    .locator(`[data-testid="code-editor"] span[title="${name}"]`)
    .first()
    .click();
}

async function expectContent(page: Page, text: string): Promise<void> {
  await expect(page.locator(".cm-content")).toContainText(text, {
    timeout: 10_000,
  });
}

// ── Deferred read seam (same pattern as TASK-492) ────────────────────

async function stubReadsDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t518OrigRead = t.read_source_file;
    w.__t518PendingReads = [] as Array<{
      id: string;
      resolve: (v: unknown) => void;
    }>;
    t.read_source_file = (id: string) =>
      new Promise((resolve) => {
        w.__t518PendingReads.push({ id, resolve });
      });
  });
}

async function pendingReadCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t518PendingReads?.length ?? 0);
}

async function releaseRead(page: Page, match: string): Promise<void> {
  await page.evaluate(
    async (m) => {
      const w = window as any;
      const idx = (
        w.__t518PendingReads as Array<{ id: string }>
      ).findIndex((p) => p.id.includes(m));
      if (idx < 0) throw new Error(`no pending read for ${m}`);
      const [pending] = w.__t518PendingReads.splice(idx, 1);
      pending.resolve(await w.__t518OrigRead(pending.id));
    },
    match,
  );
}

async function restoreStubs(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    if (w.__t518OrigRead) t.read_source_file = w.__t518OrigRead;
  });
}

test.describe("TASK-518 stay policy on active-file click", {
  tag: ["@domain"],
}, () => {
  let pageErrors: string[];

  test.beforeEach(async ({ page }) => {
    pageErrors = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootstrap(page);
  });

  test.afterEach(async ({ page }) => {
    await restoreStubs(page).catch(() => undefined);
  });

  function relevantPageErrors(): string[] {
    return pageErrors.filter((m) =>
      /injected|Unsaved changes|unhandled|changed during save/i.test(m),
    );
  }

  test("clicking active A while B opens cancels B: late reply dropped, A draft and silence preserved", async ({
    page,
  }) => {
    await makeSavedFile(page, "a518.rs", "// alpha518");
    await makeSavedFile(page, "b518.rs", "// beta518");
    await clickFile(page, "a518.rs");
    await expectContent(page, "alpha518");

    await stubReadsDeferred(page);

    // Request B: its read stays in flight.
    await clickFile(page, "b518.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);

    // Re-click the active file A: explicit stay. No new read is
    // issued for A (count stays 1) and the draft is untouched.
    await clickFile(page, "a518.rs");
    await page.waitForTimeout(400);
    expect(await pendingReadCount(page)).toBe(1);

    // B's late reply lands: dropped silently.
    await releaseRead(page, "b518");
    await page.waitForTimeout(700);

    await expectContent(page, "alpha518");
    await expect(page.locator(".cm-content")).not.toContainText("beta518");
    await expect(page.getByText(/a518\.rs • unsaved/)).toBeHidden({
      timeout: 10_000,
    });
    // No error toast (title="Click to dismiss") and no superseded
    // diagnostic text: the stay is silent, not an error.
    await expect(page.locator('[title="Click to dismiss"]')).toBeHidden({
      timeout: 10_000,
    });
    expect(relevantPageErrors()).toEqual([]);
  });
});
