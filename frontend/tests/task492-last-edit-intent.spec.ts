/**
 * TASK-492 — Preserve the last edit intention; resolve the
 * unsaved-changes dialog exactly once.
 *
 * AC1: clean A, request B, edit A while B's read is in flight —
 * the late B reply must not overwrite the new dirty text or the
 * destination (same on the forced discard path). AC2: create C
 * in flight, then open B — C lands in the catalog but never
 * steals focus or diagnostic from B. AC3: Cancel/Escape while
 * the dialog save is in flight block the deferred continuation
 * (the emitted write itself is not cancelled); a double click
 * on Save creates/opens at most once. AC4: real save/open
 * journey plus the TASK-469/470 suites staying green.
 *
 * Reply order is controlled through the DEV `__editorTest__`
 * binding seam (deferred read/write/create), as in TASK-469/470;
 * everything else is the real app over OPFS.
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

const unsavedDialog = (page: Page) =>
  page.locator('[data-testid="code-unsaved-dialog"]');

// ── Deferred seams (same pattern as TASK-469/470) ────────────────────

async function stubReadsDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t492OrigRead = t.read_source_file;
    w.__t492PendingReads = [] as Array<{
      id: string;
      resolve: (v: unknown) => void;
    }>;
    t.read_source_file = (id: string) =>
      new Promise((resolve) => {
        w.__t492PendingReads.push({ id, resolve });
      });
  });
}

async function pendingReadCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t492PendingReads?.length ?? 0);
}

async function releaseRead(page: Page, match: string): Promise<void> {
  await page.evaluate(
    async (m) => {
      const w = window as any;
      const idx = (
        w.__t492PendingReads as Array<{ id: string }>
      ).findIndex((p) => p.id.includes(m));
      if (idx < 0) throw new Error(`no pending read for ${m}`);
      const [pending] = w.__t492PendingReads.splice(idx, 1);
      pending.resolve(await w.__t492OrigRead(pending.id));
    },
    match,
  );
}

async function stubCreateDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t492OrigCreate = t.create_source_file;
    w.__t492PendingCreates = [] as Array<{
      args: unknown[];
      resolve: (v: unknown) => void;
    }>;
    t.create_source_file = (...args: unknown[]) =>
      new Promise((resolve) => {
        w.__t492PendingCreates.push({ args, resolve });
      });
  });
}

async function pendingCreateCount(page: Page): Promise<number> {
  return page.evaluate(
    () => (window as any).__t492PendingCreates?.length ?? 0,
  );
}

async function releaseNextCreate(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const w = window as any;
    const [pending] = (w.__t492PendingCreates as Array<{
      args: unknown[];
      resolve: (v: unknown) => void;
    }>).splice(0, 1);
    if (!pending) throw new Error("no pending create");
    pending.resolve(await w.__t492OrigCreate(...pending.args));
  });
}

async function stubCreateCounting(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t492OrigCreateCount = t.create_source_file;
    w.__t492CreateCalls = 0;
    t.create_source_file = (...args: unknown[]) => {
      w.__t492CreateCalls++;
      return w.__t492OrigCreateCount(...args);
    };
  });
}

async function createCallCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t492CreateCalls ?? 0);
}

async function stubWritesDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t492OrigWrite = t.write_source_file;
    w.__t492Writes = [] as string[];
    w.__t492PendingWrites = [] as Array<() => Promise<void>>;
    t.write_source_file = (id: string, content: string) =>
      new Promise<string>((resolve) => {
        w.__t492Writes.push(content);
        w.__t492PendingWrites.push(async () => {
          const r = await w.__t492OrigWrite(id, content);
          resolve(r as string);
        });
      });
  });
}

async function releaseNextWrite(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const w = window as any;
    const next = (w.__t492PendingWrites as Array<() => Promise<void>>).shift();
    if (next) await next();
  });
}

async function writeCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t492Writes?.length ?? 0);
}

async function restoreStubs(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    if (w.__t492OrigRead) t.read_source_file = w.__t492OrigRead;
    if (w.__t492OrigWrite) t.write_source_file = w.__t492OrigWrite;
    if (w.__t492OrigCreate) t.create_source_file = w.__t492OrigCreate;
    if (w.__t492OrigCreateCount)
      t.create_source_file = w.__t492OrigCreateCount;
  });
}

test.describe("TASK-492 last edit intention wins", { tag: ["@domain"] }, () => {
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

  test("edit during an open flight (clean and forced) is preserved; the late reply does not apply", async ({
    page,
  }) => {
    await makeSavedFile(page, "a492.rs", "// alpha492");
    await makeSavedFile(page, "b492.rs", "// beta492");
    await clickFile(page, "a492.rs");
    await expectContent(page, "alpha492");

    await stubReadsDeferred(page);

    // Clean leg: request B, type in A while the read is in flight.
    await clickFile(page, "b492.rs");
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await typeInEditor(page, " EDIT-DURING-OPEN");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });

    await releaseRead(page, "b492");
    await page.waitForTimeout(700);
    await expectContent(page, "EDIT-DURING-OPEN");
    await expect(page.locator(".cm-content")).not.toContainText("beta492");
    await expect(page.getByText(/a492\.rs • unsaved/)).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.getByText(/superseded by an edit/)).toBeVisible({
      timeout: 10_000,
    });

    // Forced leg: discard-confirm B, then edit A during the forced
    // read — the post-confirmation edit is the last intention.
    await clickFile(page, "b492.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-discard-btn"]').click();
    await expect.poll(() => pendingReadCount(page)).toBe(1);
    await typeInEditor(page, " EDIT-FORCE");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });

    await releaseRead(page, "b492");
    await page.waitForTimeout(700);
    await expectContent(page, "EDIT-DURING-OPEN");
    await expectContent(page, "EDIT-FORCE");
    await expect(page.locator(".cm-content")).not.toContainText("beta492");
    await expect(page.getByText(/a492\.rs • unsaved/)).toBeVisible();
    expect(relevantPageErrors()).toEqual([]);
  });

  test("create in flight superseded by a later open: catalog keeps C, focus and diagnostic stay with B", async ({
    page,
  }) => {
    await makeSavedFile(page, "a492.rs", "// alpha492");
    await makeSavedFile(page, "b492.rs", "// beta492");
    await clickFile(page, "a492.rs");
    await expectContent(page, "alpha492");

    await stubCreateDeferred(page);
    await createViaDialog(page, "c492.rs");
    await expect.poll(() => pendingCreateCount(page)).toBe(1);

    // Later intention: open B while C's creation is still in flight.
    await clickFile(page, "b492.rs");
    await expectContent(page, "beta492");

    await releaseNextCreate(page);
    await page.waitForTimeout(900);

    // C is in the catalog, but B keeps focus and no open/create
    // diagnostic from the superseded creation appears.
    await expect(
      page.getByText("c492.rs", { exact: true }).first(),
    ).toBeVisible({ timeout: 10_000 });
    await expectContent(page, "beta492");
    await expect(page.getByText(/b492\.rs$/).first()).toBeVisible();
    await expect(
      page.getByText(/but did not open it|but could not open it/),
    ).toBeHidden();
    expect(relevantPageErrors()).toEqual([]);
  });

  test("dialog resolves once: cancel/escape during save block continuation; double-click save creates once", async ({
    page,
  }) => {
    await makeSavedFile(page, "a492.rs", "// alpha492");
    await makeSavedFile(page, "b492.rs", "// beta492");
    await clickFile(page, "a492.rs");
    await expectContent(page, "alpha492");

    // Leg 1: Cancel (mouse) while the dialog save is in flight.
    await typeInEditor(page, " EDIT-CANCEL-SAVE");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    await stubWritesDeferred(page);
    await clickFile(page, "b492.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect.poll(() => writeCount(page)).toBe(1);
    // Busy UI: save/discard disabled, busy note shown, cancel live.
    await expect(
      page.locator('[data-testid="code-unsaved-save-btn"]'),
    ).toBeDisabled({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="code-unsaved-discard-btn"]'),
    ).toBeDisabled();
    await expect(
      page.locator('[data-testid="code-unsaved-busy"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="code-unsaved-cancel-btn"]'),
    ).toBeEnabled();
    await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });

    await releaseNextWrite(page);
    await page.waitForTimeout(700);
    // The emitted write landed (A is clean now) but B never opened.
    await expectContent(page, "EDIT-CANCEL-SAVE");
    await expect(page.locator(".cm-content")).not.toContainText("beta492");
    await expect(page.getByText(/a492\.rs • unsaved/)).toBeHidden({
      timeout: 10_000,
    });

    // Leg 2: double-click Save on a create intent creates once.
    await page.evaluate(() => {
      const w = window as any;
      if (w.__t492OrigWrite)
        w.__editorTest__.write_source_file = w.__t492OrigWrite;
    });
    await stubCreateCounting(page);
    await stubWritesDeferred(page);
    await typeInEditor(page, " EDIT-DUP");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    await createViaDialog(page, "dup492.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.evaluate(() => {
      const btn = document.querySelector<HTMLButtonElement>(
        '[data-testid="code-unsaved-save-btn"]',
      );
      btn?.click();
      btn?.click();
    });
    await expect.poll(() => writeCount(page)).toBe(1);
    await releaseNextWrite(page);
    await expect.poll(() => createCallCount(page)).toBe(1);
    await page.waitForTimeout(700);
    expect(await createCallCount(page)).toBe(1);
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expect(page.locator(".cm-content")).not.toContainText("alpha492");

    // Leg 3: Escape while the dialog save is in flight.
    await page.evaluate(() => {
      const w = window as any;
      if (w.__t492OrigWrite)
        w.__editorTest__.write_source_file = w.__t492OrigWrite;
    });
    await clickFile(page, "a492.rs");
    await expectContent(page, "EDIT-CANCEL-SAVE");
    await typeInEditor(page, " EDIT-ESC");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    await stubWritesDeferred(page);
    await clickFile(page, "b492.rs");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect.poll(() => writeCount(page)).toBe(1);
    await page.keyboard.press("Escape");
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await releaseNextWrite(page);
    await page.waitForTimeout(700);
    await expectContent(page, "EDIT-ESC");
    await expect(page.locator(".cm-content")).not.toContainText("beta492");
    expect(relevantPageErrors()).toEqual([]);
  });
});
