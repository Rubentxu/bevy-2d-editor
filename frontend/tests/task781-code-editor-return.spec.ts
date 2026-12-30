/**
 * TASK-781 — Keep the file, draft and cursor when returning from
 * the code editor.
 *
 * AC1: open a file full-window, edit, then try to change tool.
 * Cancel keeps cursor, selection and draft; Save-and-leave, then
 * coming back, recovers the file (content and cursor).
 * AC2: after saving, the agent read (the same OPFS
 * `read_source_file` bridge the AI context uses) matches the
 * persisted content; merely changing views (open / mode switch)
 * grants no code execution — no `hot_reload_source_wasm` fires.
 * AC3: an external change conflicts at save time: the draft is
 * kept, storage is not overwritten, and focus returns to the
 * editor. A simulated write failure behaves the same. Escape
 * cancels the guard dialog and keyboard-only navigation reaches
 * the file list, the dialog trap, and back into the editor.
 *
 * Failure/conflict seams are the DEV `__editorTest__` bridge
 * (TASK-329: wrapping a binding patches the exact registry slot
 * the app calls). Real journeys run over OPFS in the real app.
 * Config: playwright.task781.config.ts (port 53781).
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const SEED = "alpha = 1\nbravo = 2\ncharlie = 3\n";

type SelectionInfo = { text: string; collapsed: boolean } | null;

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

function parseBridge(raw: unknown): any {
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

/** Seed a source file with saved content through the bridge. */
async function seedFile(
  page: Page,
  id: string,
  name: string,
  content: string,
): Promise<void> {
  const created = await page.evaluate(
    async (args) => {
      const t = (window as any).__editorTest__;
      const normalize = (v: any): any =>
        v instanceof Map
          ? Object.fromEntries(
              [...v.entries()].map(([k, val]) => [String(k), normalize(val)]),
            )
          : Array.isArray(v)
            ? v.map(normalize)
            : v;
      return normalize(await t.create_source_file(args.id, args.name));
    },
    { id, name },
  );
  const parsedCreated = parseBridge(created);
  if (!parsedCreated?.ok) {
    throw new Error(
      `seed create ${name} failed: ${parsedCreated?.error ?? JSON.stringify(parsedCreated)}`,
    );
  }
  const written = await page.evaluate(
    async (args) => {
      const t = (window as any).__editorTest__;
      return t.write_source_file(args.id, args.content);
    },
    { id, content },
  );
  const parsedWritten = parseBridge(written);
  if (!parsedWritten?.ok) {
    throw new Error(
      `seed write ${name} failed: ${parsedWritten?.error ?? JSON.stringify(parsedWritten)}`,
    );
  }
}

async function enterCode(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
    timeout: 15_000,
  });
}

async function openFileByClick(page: Page, name: string): Promise<void> {
  await expect(
    page.locator(`[data-testid="code-editor"] span[title="${name}"]`).first(),
  ).toBeVisible({ timeout: 15_000 });
  await page
    .locator(`[data-testid="code-editor"] span[title="${name}"]`)
    .first()
    .click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

async function cmText(page: Page): Promise<string> {
  return page.evaluate(() => {
    const lines = [
      ...document.querySelectorAll<HTMLElement>(".cm-content .cm-line"),
    ].map((el) => el.textContent ?? "");
    return lines.join("\n");
  });
}

async function selectionInfo(page: Page): Promise<SelectionInfo> {
  return page.evaluate(() => {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return null;
    const range = sel.getRangeAt(0);
    return { text: range.toString(), collapsed: range.collapsed };
  });
}

/** Focus the editor by keyboard and select the whole second line. */
async function selectSecondLine(page: Page): Promise<SelectionInfo> {
  await page.keyboard.press("Control+Home");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+End");
  const info = await selectionInfo(page);
  expect(info?.text).toBe("bravo = 2");
  return info;
}

/** Append a draft edit at the end, then select line two. */
async function editAndSelect(page: Page): Promise<SelectionInfo> {
  await page.locator(".cm-content").click();
  await expect(page.locator(".cm-content")).toBeFocused();
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("// draft edit");
  await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
  return selectSecondLine(page);
}

async function bridgeRead(page: Page, id: string): Promise<string> {
  const raw = await page.evaluate(async (fileId) => {
    const t = (window as any).__editorTest__;
    return t.read_source_file(fileId);
  }, id);
  const parsed = parseBridge(raw);
  if (!parsed?.ok) {
    throw new Error(
      `bridge read ${id} failed: ${parsed?.error ?? JSON.stringify(parsed)}`,
    );
  }
  return parsed.value as string;
}

const unsavedDialog = (page: Page) =>
  page.locator('[data-testid="code-unsaved-dialog"]');

/** Press Tab (or Shift+Tab) until the predicate holds; fail otherwise. */
async function tabUntil(
  page: Page,
  key: "Tab" | "Shift+Tab",
  predicate: string,
  maxPresses = 140,
): Promise<void> {
  for (let i = 0; i < maxPresses; i++) {
    if (await page.evaluate(predicate)) return;
    await page.keyboard.press(key);
  }
  if (!(await page.evaluate(predicate))) {
    throw new Error(`tabUntil(${key}) exhausted ${maxPresses} presses`);
  }
}

const FOCUS_IN_EDITOR =
  "document.querySelector('.cm-content') != null && document.activeElement === document.querySelector('.cm-content')";

test.describe("TASK-781 code editor return", () => {
  test.beforeEach(async ({ page }) => {
    await bootstrap(page);
  });

  test("AC1: cancel a tool change keeps draft, selection and editor focus", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await seedFile(page, "b", "b.rs", "beta = 9\n");
    await enterCode(page);
    await openFileByClick(page, "a.rs");
    await expect
      .poll(() => cmText(page), { timeout: 10_000 })
      .toContain("bravo = 2");

    const before = await editAndSelect(page);
    const draftText = await cmText(page);
    expect(draftText).toContain("// draft edit");

    // Tool change with a dirty draft defers behind the guard dialog.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await expect(page.locator(".cm-editor")).toBeVisible();

    await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    // Draft, dirty state and selection survived; focus is back in
    // the editor (not stranded on the clicked tab or <body>).
    expect(await cmText(page)).toBe(draftText);
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await selectionInfo(page)).toEqual(before);
    // Nothing was saved by cancelling.
    expect(await bridgeRead(page, "a")).toBe(SEED);

    // Same contract on the in-editor file-switch dialog.
    await page
      .locator('[data-testid="code-editor"] span[title="b.rs"]')
      .first()
      .click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    expect(await cmText(page)).toBe(draftText);
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await selectionInfo(page)).toEqual(before);
    expect(await bridgeRead(page, "a")).toBe(SEED);
  });

  test("AC1+AC2: save-and-leave then return recovers file, content and cursor", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await enterCode(page);
    await openFileByClick(page, "a.rs");
    const before = await editAndSelect(page);
    const savedText = `${SEED}\n// draft edit`;

    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 15_000 });
    await expect(page.locator(".cm-editor")).toBeHidden({ timeout: 10_000 });
    // The save really persisted before the leave.
    expect(await bridgeRead(page, "a")).toBe(savedText);

    // Back to Code: the file reopens on its own with the saved
    // content and the cursor/selection it was left with.
    await page.locator('[data-testid="task27-doc-tab-code"]').click();
    await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
    expect((await cmText(page)).replace(/\n$/, "")).toBe(
      savedText.replace(/\n$/, ""),
    );
    await tabUntil(page, "Tab", FOCUS_IN_EDITOR);
    // Even entering by Tab, the remembered selection is the
    // live one (the editor re-applies it on first focus).
    expect(await selectionInfo(page)).toEqual(before);
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
  });

  test("AC2: agent read matches persisted content; view changes grant no execution", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await seedFile(page, "b", "b.rs", "beta = 9\n");
    // Count execution grants from now on (save included). Wrapping
    // the DEV binding patches the registry slot the bus calls.
    await page.evaluate(() => {
      const w = window as any;
      const t = w.__editorTest__;
      w.__hrCalls = [] as string[];
      const orig = t.hot_reload_source_wasm;
      t.hot_reload_source_wasm = (id: string) => {
        w.__hrCalls.push(id);
        return orig(id);
      };
    });
    const hrCalls = () =>
      page.evaluate(() => (window as any).__hrCalls as string[]);

    await enterCode(page);
    await openFileByClick(page, "a.rs");
    // Clean view changes: mode round-trip and opening another file.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="task27-doc-tab-code"]').click();
    await openFileByClick(page, "b.rs");
    expect(await hrCalls()).toEqual([]);

    // Edit + save: the persisted read (agent path) is exact, and
    // only the save itself notifies execution.
    await page.locator(".cm-content").click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("// persisted");
    await page.keyboard.press("Control+s");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 15_000 });
    expect(await bridgeRead(page, "b")).toBe("beta = 9\n// persisted");
    await expect
      .poll(async () => (await hrCalls()).length, { timeout: 10_000 })
      .toBeGreaterThan(0);
  });

  test("AC3: external conflict keeps the draft, storage and editor focus", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await enterCode(page);
    await openFileByClick(page, "a.rs");
    const before = await editAndSelect(page);
    const draftText = await cmText(page);

    // Someone else writes the file behind the editor's back.
    await page.evaluate(async () => {
      const t = (window as any).__editorTest__;
      const raw = await t.write_source_file("a", "external change\n");
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (!parsed?.ok)
        throw new Error(`external write failed: ${parsed?.error}`);
    });

    await page.keyboard.press("Control+s");
    await expect(page.getByText(/changed on disk/)).toBeVisible({
      timeout: 10_000,
    });
    expect(await cmText(page)).toBe(draftText);
    expect(await bridgeRead(page, "a")).toBe("external change\n");
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await selectionInfo(page)).toEqual(before);

    // Save-and-leave hits the same conflict: dialog stays, draft
    // kept; Escape then returns focus to the editor.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="code-unsaved-save-btn"]').click();
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
    await expect(page.getByText(/Save failed/)).toBeVisible({
      timeout: 10_000,
    });
    await page.keyboard.press("Escape");
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await cmText(page)).toBe(draftText);
    expect(await selectionInfo(page)).toEqual(before);
    expect(await bridgeRead(page, "a")).toBe("external change\n");
  });

  test("AC3: simulated write failure keeps the draft; retry saves", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await enterCode(page);
    await openFileByClick(page, "a.rs");
    const before = await editAndSelect(page);
    const draftText = await cmText(page);

    await page.evaluate(() => {
      const w = window as any;
      const t = w.__editorTest__;
      w.__origWrite = t.write_source_file;
      t.write_source_file = async () =>
        JSON.stringify({
          ok: false,
          error: "simulated write failure (TASK-781)",
        });
    });
    await page.keyboard.press("Control+s");
    await expect(page.getByText(/simulated write failure/)).toBeVisible({
      timeout: 10_000,
    });
    expect(await cmText(page)).toBe(draftText);
    expect(await bridgeRead(page, "a")).toBe(SEED);
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await selectionInfo(page)).toEqual(before);

    await page.evaluate(() => {
      const w = window as any;
      w.__editorTest__.write_source_file = w.__origWrite;
    });
    await page.keyboard.press("Control+s");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 15_000 });
    expect(await bridgeRead(page, "a")).toBe(`${SEED}\n// draft edit`);
  });

  test("AC3: keyboard-only open, dialog trap, Escape and focus return", async ({
    page,
  }) => {
    await seedFile(page, "a", "a.rs", SEED);
    await enterCode(page);
    // Mode landing puts focus on the Code document tab (TASK-551);
    // from there the whole journey below uses only the keyboard.
    await expect
      .poll(
        () =>
          page.evaluate(
            () =>
              (document.activeElement as HTMLElement | null)?.getAttribute(
                "data-testid",
              ) ?? null,
          ),
        { timeout: 10_000 },
      )
      .toBe("task27-doc-tab-code");

    // Tab to the file entry and open it with Enter.
    await tabUntil(
      page,
      "Tab",
      "document.activeElement?.getAttribute('data-testid') === 'code-file-item'",
    );
    await page.keyboard.press("Enter");
    await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });

    // Into the editor by Tab, edit and select by keyboard.
    await tabUntil(page, "Tab", FOCUS_IN_EDITOR);
    await page.keyboard.press("Control+End");
    await page.keyboard.press("Enter");
    await page.keyboard.type("// keyboard edit");
    await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
    const before = await selectSecondLine(page);
    const draftText = await cmText(page);

    // Back out to the Scene tab with Shift+Tab and activate it.
    // (Tab leaves the editor surface itself: first press exits
    // CodeMirror to the surrounding chrome, the rest follow
    // native backward tab order — hence the generous cap.)
    await tabUntil(
      page,
      "Shift+Tab",
      "document.activeElement?.getAttribute('data-testid') === 'task27-doc-tab-scene'",
      300,
    );
    await page.keyboard.press("Enter");
    await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });

    // Dialog keyboard contract: initial focus on Cancel, Tab and
    // Shift+Tab stay trapped inside the dialog.
    await expect(
      page.locator('[data-testid="code-unsaved-cancel-btn"]'),
    ).toBeFocused({ timeout: 10_000 });
    await page.keyboard.press("Tab");
    await expect(
      page.locator('[data-testid="code-unsaved-save-btn"]'),
    ).toBeFocused({ timeout: 10_000 });
    await page.keyboard.press("Tab");
    await page.keyboard.press("Tab");
    await expect(
      page.locator('[data-testid="code-unsaved-cancel-btn"]'),
    ).toBeFocused({ timeout: 10_000 });
    await page.keyboard.press("Shift+Tab");
    await expect(
      page.locator('[data-testid="code-unsaved-discard-btn"]'),
    ).toBeFocused({ timeout: 10_000 });

    // Escape cancels: draft, selection and editor focus survive.
    await page.keyboard.press("Escape");
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expect(page.locator(".cm-content")).toBeFocused({ timeout: 10_000 });
    expect(await cmText(page)).toBe(draftText);
    expect(await selectionInfo(page)).toEqual(before);
    expect(await bridgeRead(page, "a")).toBe(SEED);
  });
});
