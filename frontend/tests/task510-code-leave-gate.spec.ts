/**
 * TASK-510 — Reuse the single-resolution gate when leaving code mode.
 *
 * AC1: Cancel/Escape during the dialog save flight prevents the
 * already-requested navigation even when the emitted write later
 * lands; a double attempt does not navigate twice. AC2: a failed
 * save re-arms the same intention — dialog, draft and destination
 * stay, the button shows the wait while busy and allows retry.
 * AC3: the pure gate matrix (code-file-intent.test.ts) plus this
 * real leave journey, keeping TASK-492 green.
 *
 * The leaving path is the AppShell/useSceneHandlers trio
 * (handleCodeSaveAndLeave / handleCodeDiscardAndLeave /
 * handleCodeCancelBack), which TASK-492 deliberately left outside
 * its gate: the dialog there rendered with busy=false, so a
 * Cancel during the flight cleared the state while the captured
 * continuation still navigated after `await code.save()`.
 *
 * Write order is controlled through the DEV `__editorTest__`
 * binding seam (deferred write_source_file), as in TASK-469/492;
 * everything else is the real app over OPFS.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE_NAME = "task510.rs";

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
}

async function mode(page: Page): Promise<string> {
  return page.evaluate(
    () => (window as any).__editorTest__?.getEditorMode?.() ?? "unknown",
  );
}

async function openCodeWithFile(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
    timeout: 15_000,
  });
  await page.getByRole("button", { name: "+ New File" }).click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(FILE_NAME);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

async function typeInEditor(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.type(text);
}

async function stubWritesDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t510OrigWrite = t.write_source_file;
    w.__t510Writes = [] as string[];
    w.__t510PendingWrites = [] as Array<{
      run: () => Promise<void>;
      fail: () => Promise<void>;
    }>;
    t.write_source_file = (id: string, content: string) =>
      new Promise<string>((resolve, reject) => {
        w.__t510Writes.push(content);
        w.__t510PendingWrites.push({
          run: async () => {
            const r = await w.__t510OrigWrite(id, content);
            resolve(r as string);
          },
          fail: async () => {
            reject(new Error("injected write failure TASK510"));
          },
        });
      });
  });
}

async function releaseNextWrite(
  page: Page,
  outcome: "ok" | "fail" = "ok",
): Promise<void> {
  await page.evaluate(async (o) => {
    const w = window as any;
    const next = (
      w.__t510PendingWrites as Array<{
        run: () => Promise<void>;
        fail: () => Promise<void>;
      }>
    ).shift();
    if (next) await (o === "fail" ? next.fail() : next.run());
  }, outcome);
}

async function writeCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t510Writes?.length ?? 0);
}

async function restoreWrite(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t510OrigWrite) {
      w.__editorTest__.write_source_file = w.__t510OrigWrite;
    }
  });
}

/** Request scene mode from dirty code: the guard dialog defers it. */
async function requestLeaveToScene(page: Page): Promise<void> {
  await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
  await page.locator('[data-testid="task27-doc-tab-scene"]').click();
  await expect(page.locator('[data-testid="code-unsaved-dialog"]')).toBeVisible(
    { timeout: 10_000 },
  );
}

const unsavedDialog = (page: Page) =>
  page.locator('[data-testid="code-unsaved-dialog"]');
const saveBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-save-btn"]');
const discardBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-discard-btn"]');
const cancelBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-cancel-btn"]');

test.describe(
  "TASK-510 single-resolution code leave",
  { tag: ["@domain"] },
  () => {
    let pageErrors: string[];

    test.beforeEach(async ({ page }) => {
      pageErrors = [];
      page.on("pageerror", (e) => pageErrors.push(String(e)));
      await bootstrap(page);
      await openCodeWithFile(page);
    });

    test.afterEach(async ({ page }) => {
      await restoreWrite(page).catch(() => undefined);
    });

    function relevantPageErrors(): string[] {
      return pageErrors.filter((m) =>
        /injected|changed during save|unhandled/i.test(m),
      );
    }

    test("save flight shows busy, disables save/discard, and release leaves to scene exactly once", async ({
      page,
    }) => {
      await typeInEditor(page, "// task510 save-ok draft");
      await stubWritesDeferred(page);
      await requestLeaveToScene(page);

      await saveBtn(page).click();
      await expect.poll(() => writeCount(page)).toBe(1);
      // AC2: the button shows the wait; Save/Discard are disabled so
      // the resolution can only be claimed once, Cancel stays live.
      await expect(
        page.locator('[data-testid="code-unsaved-busy"]'),
      ).toBeVisible({ timeout: 10_000 });
      await expect(saveBtn(page)).toBeDisabled();
      await expect(discardBtn(page)).toBeDisabled();
      await expect(cancelBtn(page)).toBeEnabled();
      expect(await mode(page)).toBe("code");

      // A repeated leave request during the flight is refused by the
      // still-open guard (no second navigation is queued).
      await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
      expect(await mode(page)).toBe("code");

      await releaseNextWrite(page, "ok");
      await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
      expect(await mode(page)).toBe("scene");
      expect(relevantPageErrors()).toEqual([]);
    });

    test("cancel (mouse) during the save flight prevents the leave even when the write lands", async ({
      page,
    }) => {
      await typeInEditor(page, "// task510 cancel-flight draft");
      await stubWritesDeferred(page);
      await requestLeaveToScene(page);

      await saveBtn(page).click();
      await expect.poll(() => writeCount(page)).toBe(1);
      await expect(
        page.locator('[data-testid="code-unsaved-busy"]'),
      ).toBeVisible({ timeout: 10_000 });
      await cancelBtn(page).click();
      await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });

      // The emitted write lands, but its continuation must not:
      // the requested scene leave was cancelled.
      await releaseNextWrite(page, "ok");
      await page.waitForTimeout(900);
      expect(await mode(page)).toBe("code");
      await expect(unsavedDialog(page)).toBeHidden();
      await expect(page.locator(".cm-content")).toContainText(
        "task510 cancel-flight draft",
      );
      // Write landed -> the draft is clean now, still in code mode.
      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
      expect(relevantPageErrors()).toEqual([]);
    });

    test("escape during the save flight prevents the leave even when the write lands", async ({
      page,
    }) => {
      await typeInEditor(page, "// task510 escape-flight draft");
      await stubWritesDeferred(page);
      await requestLeaveToScene(page);

      await saveBtn(page).click();
      await expect.poll(() => writeCount(page)).toBe(1);
      await page.keyboard.press("Escape");
      await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });

      await releaseNextWrite(page, "ok");
      await page.waitForTimeout(900);
      expect(await mode(page)).toBe("code");
      await expect(page.locator(".cm-content")).toContainText(
        "task510 escape-flight draft",
      );
      expect(relevantPageErrors()).toEqual([]);
    });

    test("failed save re-arms: dialog, draft and destination stay; retry leaves", async ({
      page,
    }) => {
      await typeInEditor(page, "// task510 failed-save draft");
      await stubWritesDeferred(page);
      await requestLeaveToScene(page);

      await saveBtn(page).click();
      await expect.poll(() => writeCount(page)).toBe(1);
      await expect(
        page.locator('[data-testid="code-unsaved-busy"]'),
      ).toBeVisible({ timeout: 10_000 });
      await expect(saveBtn(page)).toBeDisabled();

      await releaseNextWrite(page, "fail");
      // Re-armed: dialog open, busy cleared, buttons live, cause shown.
      await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
      await expect(
        page.locator('[data-testid="code-unsaved-busy"]'),
      ).toBeHidden({
        timeout: 10_000,
      });
      await expect(saveBtn(page)).toBeEnabled();
      await expect(page.locator('[data-testid="toast-error"]')).toContainText(
        "injected write failure TASK510",
        { timeout: 10_000 },
      );
      expect(await mode(page)).toBe("code");
      await expect(page.locator(".cm-content")).toContainText(
        "task510 failed-save draft",
      );
      await expect(page.getByText(/• unsaved/)).toBeVisible();

      // Retry with the real write: the same destination is reached once.
      await restoreWrite(page);
      await saveBtn(page).click();
      await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
      expect(await mode(page)).toBe("scene");
      expect(relevantPageErrors()).toEqual([]);
    });
  },
);
