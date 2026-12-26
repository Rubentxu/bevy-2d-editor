/**
 * TASK-469 — Keep the draft when "Save and leave" fails.
 *
 * AC1: a storage rejection ({ok:false}), a thrown exception, keep
 * the dirty dialog open with the text, the destination and a
 * visible cause (toast). AC2: an edit landing during the write
 * leaves the document dirty against what was really written, a
 * return to the written text is clean, and overlapping saves
 * serialize so the latest text wins in storage. AC3: a correct
 * save navigates once and the text survives reopening; Ctrl+S
 * reports failures in the editor without unhandled rejections.
 *
 * Failure injection replaces the real `write_source_file` binding
 * through the DEV `__editorTest__` accessor, whose setter delegates
 * to the internal bridge registry the app calls (engine-bridge.ts
 * TASK-329 note) — the app under test is the real one, only the
 * storage outcome is controlled. Deferred writes release through
 * the original binding so persisted text is real.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE_NAME = "task469.rs";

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

type WriteStub = "reject" | "throw" | "defer";

async function stubWrite(page: Page, kind: WriteStub): Promise<void> {
  await page.evaluate((k) => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__task469OrigWrite = t.write_source_file;
    w.__task469Writes = [] as string[];
    w.__task469Pending = [] as Array<() => Promise<void>>;
    if (k === "reject") {
      t.write_source_file = async () =>
        JSON.stringify({
          ok: false,
          error: "injected write failure TASK469",
        });
    } else if (k === "throw") {
      t.write_source_file = async () => {
        throw new Error("injected write exception TASK469");
      };
    } else {
      t.write_source_file = (id: string, content: string) =>
        new Promise<string>((resolve) => {
          w.__task469Writes.push(content);
          w.__task469Pending.push(async () => {
            const r = await w.__task469OrigWrite(id, content);
            resolve(r as string);
          });
        });
    }
  }, kind);
}

async function restoreWrite(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__task469OrigWrite) {
      w.__editorTest__.write_source_file = w.__task469OrigWrite;
    }
  });
}

async function releaseNextWrite(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const w = window as any;
    const next = (w.__task469Pending as Array<() => Promise<void>>).shift();
    if (next) await next();
  });
}

async function writeCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__task469Writes?.length ?? 0);
}

async function reopenFile(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await page.getByText(FILE_NAME).first().click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

test.describe(
  "TASK-469 save failure keeps the draft",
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
      // Leave no stub behind for the next context's sake (fresh
      // contexts isolate storage, but the restore is free).
      await restoreWrite(page).catch(() => undefined);
    });

    function relevantPageErrors(): string[] {
      return pageErrors.filter((m) =>
        /injected|changed during save|No matching source file|unhandled/i.test(
          m,
        ),
      );
    }

    test("dialog Save rejected by storage keeps dialog, text, destination and shows the cause; retry persists", async ({
      page,
    }) => {
      await typeInEditor(page, "// task469 rejected-save draft");
      await expect(page.getByText(/• unsaved/)).toBeVisible({
        timeout: 10_000,
      });

      await stubWrite(page, "reject");
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="code-unsaved-save-btn"]').click();

      // Dialog, destination and text all stay; the cause is visible.
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({ timeout: 10_000 });
      expect(await mode(page)).toBe("code");
      await expect(page.locator('[data-testid="toast-error"]')).toContainText(
        "injected write failure TASK469",
        { timeout: 10_000 },
      );
      await expect(page.locator(".cm-content")).toContainText(
        "task469 rejected-save draft",
      );
      await expect(page.getByText(/• unsaved/)).toBeVisible();

      await restoreWrite(page);
      await page.locator('[data-testid="code-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeHidden({ timeout: 10_000 });
      expect(await mode(page)).toBe("scene");

      await reopenFile(page);
      await expect(page.locator(".cm-content")).toContainText(
        "task469 rejected-save draft",
      );
      expect(relevantPageErrors()).toEqual([]);
    });

    test("dialog Save throwing keeps dialog and text; Cancel keeps editing", async ({
      page,
    }) => {
      await typeInEditor(page, "// task469 thrown-save draft");
      await stubWrite(page, "throw");
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="code-unsaved-save-btn"]').click();

      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({ timeout: 10_000 });
      expect(await mode(page)).toBe("code");
      await expect(page.locator('[data-testid="toast-error"]')).toContainText(
        "injected write exception TASK469",
        { timeout: 10_000 },
      );
      await expect(page.locator(".cm-content")).toContainText(
        "task469 thrown-save draft",
      );

      await restoreWrite(page);
      await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeHidden({ timeout: 10_000 });
      expect(await mode(page)).toBe("code");
      await expect(page.getByText(/• unsaved/)).toBeVisible();
    });

    test("Ctrl+S failure reports in the editor without unhandled rejection", async ({
      page,
    }) => {
      await typeInEditor(page, "// task469 ctrl-s draft");
      await stubWrite(page, "reject");
      await page.keyboard.press("Control+s");

      await expect(
        page.getByText(/injected write failure TASK469/),
      ).toBeVisible({ timeout: 10_000 });
      await expect(page.getByText(/• unsaved/)).toBeVisible();
      expect(await mode(page)).toBe("code");

      await restoreWrite(page);
      await page.keyboard.press("Control+s");
      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
      await expect(
        page.getByText(/injected write failure TASK469/),
      ).toBeHidden();
      expect(relevantPageErrors()).toEqual([]);
    });

    test("edit during write stays dirty against the written text; retry persists the latest", async ({
      page,
    }) => {
      await stubWrite(page, "defer");
      await typeInEditor(page, "// task469 during-write");
      await page.keyboard.press("Control+s");
      await expect.poll(() => writeCount(page)).toBe(1);

      await typeInEditor(page, " plus-more");
      await releaseNextWrite(page);

      await expect(page.getByText(/changed during save/)).toBeVisible({
        timeout: 10_000,
      });
      await expect(page.getByText(/• unsaved/)).toBeVisible();

      await restoreWrite(page);
      await page.keyboard.press("Control+s");
      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });

      await reopenFile(page);
      await expect(page.locator(".cm-content")).toContainText(
        "task469 during-write plus-more",
      );
      expect(relevantPageErrors()).toEqual([]);
    });

    test("returning to the written text during write leaves nothing unsaved", async ({
      page,
    }) => {
      await stubWrite(page, "defer");
      await typeInEditor(page, "// task469 return-to-same");
      await page.keyboard.press("Control+s");
      await expect.poll(() => writeCount(page)).toBe(1);

      await page.keyboard.type("X");
      await page.keyboard.press("Backspace");
      await releaseNextWrite(page);

      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
      await expect(page.getByText(/changed during save/)).toBeHidden();
      expect(relevantPageErrors()).toEqual([]);
    });

    test("overlapping saves serialize and the latest text wins in storage", async ({
      page,
    }) => {
      await stubWrite(page, "defer");
      await typeInEditor(page, "// task469 overlap");
      await page.keyboard.press("Control+s");
      await expect.poll(() => writeCount(page)).toBe(1);

      await typeInEditor(page, " TAIL");
      await page.waitForTimeout(300);
      await page.keyboard.press("Control+s");
      await page.waitForTimeout(300);
      // The second write has not started: saves serialize in order.
      expect(await writeCount(page)).toBe(1);

      await releaseNextWrite(page);
      await expect.poll(() => writeCount(page)).toBe(2);
      await releaseNextWrite(page);

      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
      await restoreWrite(page);
      await reopenFile(page);
      await expect(page.locator(".cm-content")).toContainText(
        "task469 overlap TAIL",
      );
      expect(relevantPageErrors()).toEqual([]);
    });
  },
);
