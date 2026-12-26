/**
 * TASK-470 — Protect source-file opening and discard stale replies.
 *
 * AC1: with unsaved changes, opening another file or create-and-open
 * offers save / discard / cancel (reusing the TASK-469 strict save
 * behind the code-unsaved dialog); reopening the active file keeps
 * the draft. AC2: request A then B — B wins in both reply orders,
 * and a stale reply neither replaces the document nor erases a
 * newer error. AC3: a successful create whose open fails keeps the
 * cause visible (naming the created file) and never re-creates.
 *
 * Layer choice: Playwright against the real app, controlling reply
 * order through the same `__editorTest__` binding seam TASK-469
 * used for writes — read_source_file replies are deferred and
 * released in the chosen order, create_source_file is counted.
 * No hook-only harness exists in this repo (no vitest), and the
 * browser journey is required evidence for AC1 anyway.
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
  // Let the controlled editor replace the previous document with
  // the new empty one before typing, so text lands in this file only.
  await expect(page.locator(".cm-content")).toBeEmpty({ timeout: 10_000 });
  await typeInEditor(page, text);
  await page.keyboard.press("Control+s");
  await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
}

async function clickFile(page: Page, name: string): Promise<void> {
  // Title-scoped to the list item span: the 1s list refresh can
  // re-render rows between resolution and click, so a bare text
  // locator may land on a neighbouring row.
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

const unsavedDialog = (page: Page) =>
  page.locator('[data-testid="code-unsaved-dialog"]');

// ── Deferred-read seam (reply-order control) ─────────────────────────

async function stubReadsDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t470OrigRead = t.read_source_file;
    w.__t470PendingReads = [] as Array<{
      id: string;
      resolve: (v: unknown) => void;
    }>;
    w.__t470ReadCalls = [] as string[];
    t.read_source_file = (id: string) =>
      new Promise((resolve) => {
        w.__t470ReadCalls.push(id);
        w.__t470PendingReads.push({ id, resolve });
      });
  });
}

async function pendingReadCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t470PendingReads?.length ?? 0);
}

async function releaseRead(
  page: Page,
  match: string,
  error?: string,
): Promise<void> {
  await page.evaluate(
    async ({ match, error }) => {
      const w = window as any;
      const idx = (w.__t470PendingReads as Array<{ id: string }>).findIndex(
        (p) => p.id.includes(match),
      );
      if (idx < 0) throw new Error(`no pending read for ${match}`);
      const [pending] = w.__t470PendingReads.splice(idx, 1);
      if (error) {
        pending.resolve(JSON.stringify({ ok: false, error }));
      } else {
        pending.resolve(await w.__t470OrigRead(pending.id));
      }
    },
    { match, error },
  );
}

async function restoreReads(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t470OrigRead) w.__editorTest__.read_source_file = w.__t470OrigRead;
  });
}

// ── Create-counting / write-reject seams ─────────────────────────────

async function stubCreateCounting(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t470OrigCreate = t.create_source_file;
    w.__t470CreateCalls = 0;
    t.create_source_file = (...args: unknown[]) => {
      w.__t470CreateCalls++;
      return w.__t470OrigCreate(...args);
    };
  });
}

async function createCallCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t470CreateCalls ?? 0);
}

async function restoreCreate(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t470OrigCreate)
      w.__editorTest__.create_source_file = w.__t470OrigCreate;
  });
}

async function stubWriteReject(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t470OrigWrite = t.write_source_file;
    t.write_source_file = async () =>
      JSON.stringify({
        ok: false,
        error: "injected write failure TASK470",
      });
  });
}

async function restoreWrite(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t470OrigWrite)
      w.__editorTest__.write_source_file = w.__t470OrigWrite;
  });
}

test.describe("TASK-470 open guard and stale replies", { tag: ["@domain"] }, () => {
  let pageErrors: string[];

  test.beforeEach(async ({ page }) => {
    pageErrors = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootstrap(page);
  });

  test.afterEach(async ({ page }) => {
    await restoreReads(page).catch(() => undefined);
    await restoreCreate(page).catch(() => undefined);
    await restoreWrite(page).catch(() => undefined);
  });

  function relevantPageErrors(): string[] {
    return pageErrors.filter((m) =>
      /injected|Unsaved changes|unhandled/i.test(m),
    );
  }

  test("switching files with a dirty draft offers save/discard/cancel; reopening the active file keeps the draft", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await makeSavedFile(page, "b470.rs", "// beta470");
    await clickFile(page, "a470.rs");
    await expectContent(page, "alpha470");

    await typeInEditor(page, " EDIT-A");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });

    // Reopen the active file: no decision, draft preserved.
    await clickFile(page, "a470.rs");
    await page.waitForTimeout(400);
    await expect(unsavedDialog(page)).toBeHidden();
    await expectContent(page, "EDIT-A");
    await expect(page.getByText(/• unsaved/)).toBeVisible();

    // Cancel: stay on a470 with the draft.
    await clickFile(page, "b470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await expectContent(page, "EDIT-A");
    await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expectContent(page, "EDIT-A");
    await expect(page.getByText(/• unsaved/)).toBeVisible();

    // Discard: switch to b470, the edit is gone from a470.
    await clickFile(page, "b470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-discard-btn"]').click();
    await expectContent(page, "beta470");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
    await clickFile(page, "a470.rs");
    await expectContent(page, "alpha470");
    await expect(page.locator(".cm-content")).not.toContainText("EDIT-A");

    // Save: a rejected save keeps dialog/draft; a confirmed save switches.
    await typeInEditor(page, " EDIT-A2");
    await stubWriteReject(page);
    await clickFile(page, "b470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await expect(
      page.getByText(/injected write failure TASK470/),
    ).toBeVisible({ timeout: 10_000 });
    await expectContent(page, "EDIT-A2");
    await restoreWrite(page);
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expectContent(page, "beta470");
    await clickFile(page, "a470.rs");
    await expectContent(page, "EDIT-A2");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
    expect(relevantPageErrors()).toEqual([]);
  });

  test("create-and-open with a dirty draft asks first: cancel creates nothing, discard creates and opens, save creates and opens", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await stubCreateCounting(page);
    await typeInEditor(page, " EDIT-CREATE");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });

    // Cancel: nothing created.
    await createViaDialog(page, "c470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    expect(await createCallCount(page)).toBe(0);
    await expect(page.getByText("c470.rs", { exact: true })).toHaveCount(0);
    await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expectContent(page, "EDIT-CREATE");
    expect(await createCallCount(page)).toBe(0);

    // Discard: created once and opened, draft dropped.
    await createViaDialog(page, "c470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-discard-btn"]').click();
    await expect(page.getByText("c470.rs", { exact: true }).first()).toBeVisible(
      { timeout: 10_000 },
    );
    await expect.poll(() => createCallCount(page)).toBe(1);
    await expect(page.locator(".cm-content")).not.toContainText("alpha470");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });

    // Save: the dirty c470 draft persists, then d470 is created/opened.
    await typeInEditor(page, "// charlie470");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    await createViaDialog(page, "d470.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    expect(await createCallCount(page)).toBe(1);
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect(page.getByText("d470.rs", { exact: true }).first()).toBeVisible(
      { timeout: 10_000 },
    );
    await expect.poll(() => createCallCount(page)).toBe(2);
    await clickFile(page, "c470.rs");
    await expectContent(page, "charlie470");
    expect(relevantPageErrors()).toEqual([]);
  });

  test("A requested then B, B replies first: the late A reply does not replace B", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await makeSavedFile(page, "b470.rs", "// beta470");
    await makeSavedFile(page, "c470.rs", "// gamma470");
    await stubReadsDeferred(page);

    await clickFile(page, "a470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await clickFile(page, "b470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(2);

    await releaseRead(page, "b470");
    await expectContent(page, "beta470");

    await releaseRead(page, "a470");
    await page.waitForTimeout(700);
    await expectContent(page, "beta470");
    await expect(page.locator(".cm-content")).not.toContainText("alpha470");
    await expect(page.locator(".cm-content")).not.toContainText("gamma470");
    await expect(
      page
        .locator('[data-testid="code-editor"] div')
        .filter({ hasText: /^b470\.rs$/ })
        .first(),
    ).toBeVisible({ timeout: 10_000 });
    expect(relevantPageErrors()).toEqual([]);
  });

  test("A requested then B, A replies first: the stale A reply is dropped and B still wins", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await makeSavedFile(page, "b470.rs", "// beta470");
    await makeSavedFile(page, "c470.rs", "// gamma470");
    await stubReadsDeferred(page);

    await clickFile(page, "a470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await clickFile(page, "b470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(2);

    await releaseRead(page, "a470");
    await page.waitForTimeout(700);
    // A arrived first but was already superseded: still on c470.
    await expectContent(page, "gamma470");

    await releaseRead(page, "b470");
    await expectContent(page, "beta470");
    expect(relevantPageErrors()).toEqual([]);
  });

  test("a stale success does not erase a newer error; a stale error does not appear after B wins", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await makeSavedFile(page, "b470.rs", "// beta470");
    await makeSavedFile(page, "c470.rs", "// gamma470");
    await stubReadsDeferred(page);

    // Leg 1: A (ok, deferred) then B (fails fast). A's late success
    // must neither open A nor clear B's error.
    await clickFile(page, "a470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await clickFile(page, "b470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(2);
    await releaseRead(page, "b470", "injected read failure TASK470 b470");
    await expect(
      page.getByText(/injected read failure TASK470 b470/),
    ).toBeVisible({ timeout: 10_000 });
    await releaseRead(page, "a470");
    await page.waitForTimeout(700);
    await expectContent(page, "gamma470");
    await expect(
      page.getByText(/injected read failure TASK470 b470/),
    ).toBeVisible();

    // Leg 2: A (fails late) then B (ok). B wins; A's late error
    // must not surface.
    await clickFile(page, "a470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await clickFile(page, "b470.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(2);
    await releaseRead(page, "b470");
    await expectContent(page, "beta470");
    await releaseRead(page, "a470", "injected read failure TASK470 a470-late");
    await page.waitForTimeout(700);
    await expectContent(page, "beta470");
    await expect(
      page.getByText(/injected read failure TASK470 a470-late/),
    ).toBeHidden();
    expect(relevantPageErrors()).toEqual([]);
  });

  test("create succeeds but open fails: cause stays visible naming the file, no duplicate create, list click opens it", async ({
    page,
  }) => {
    await makeSavedFile(page, "a470.rs", "// alpha470");
    await stubCreateCounting(page);
    await page.evaluate(() => {
      const w = window as any;
      const t = w.__editorTest__;
      w.__t470OrigRead = t.read_source_file;
      t.read_source_file = async (id: string) =>
        id.includes("new470")
          ? JSON.stringify({
              ok: false,
              error: "injected open failure TASK470 new470",
            })
          : w.__t470OrigRead(id);
    });

    await createViaDialog(page, "new470.rs");
    await expect(
      page.getByText(
        /Created "new470\.rs" but could not open it: injected open failure TASK470 new470/,
      ),
    ).toBeVisible({ timeout: 10_000 });
    expect(await createCallCount(page)).toBe(1);
    // The previous document/draft survived; the file exists in the list.
    await expectContent(page, "alpha470");
    await expect(page.getByText("new470.rs", { exact: true }).first()).toBeVisible();

    // Opening from the list (not re-creating) now succeeds.
    await restoreReads(page);
    await clickFile(page, "new470.rs");
    await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 10_000 });
    await expect(page.locator(".cm-content")).not.toContainText("alpha470");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
    expect(await createCallCount(page)).toBe(1);
    expect(relevantPageErrors()).toEqual([]);
  });
});
