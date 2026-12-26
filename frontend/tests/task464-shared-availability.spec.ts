import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  buildEditorCommands,
  findEditorCommand,
  type EditorCommandDescriptor,
} from "../src/commands/editorCommands";

/**
 * TASK-464 — shared availability and modifiers between menu and
 * keyboard.
 *
 * R8-F findings under test:
 *  1. Ctrl+Alt+N / Ctrl+Alt+O fired New Scene / Load because key
 *     matching ignored extra modifiers. Policy now: a chord fires
 *     only on its exact declared modifier set; Alt (Ctrl+Alt /
 *     AltGr) stays free unless a catalog descriptor declares it
 *     (none does). Ctrl+N / Ctrl+O still fire exactly once.
 *  2. The TASK-443 engineReady availability lived only in the
 *     menu; the keyboard executed before the engine was ready.
 *     The catalog now declares engine readiness once
 *     (isAvailable + run no-op) and menu/keyboard/palette all
 *     consult that declaration.
 *  3. Browser verification: text fields keep editing (classic
 *     Ctrl+A/C/V/X, plain characters, no entity/scene hijack),
 *     Play toggles, Load opens via Ctrl+O only, and dialogs
 *     cancel with Escape.
 */

const MOD = process.platform === "darwin" ? "Cmd" : "Ctrl";

async function boot(page: Page) {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await page.evaluate(() => {
    const active = document.activeElement as HTMLElement | null;
    if (active && typeof active.blur === "function") active.blur();
  });
}

/** Tabs created by the New Scene action (`scene_<timestamp>`). */
async function createdSceneTabCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      Array.from(
        document.querySelectorAll("[data-testid^='scene-tab-']"),
      ).filter((el) =>
        /^scene-tab-scene_\d+$/.test(el.getAttribute("data-testid") ?? ""),
      ).length,
  );
}

async function hierarchyEntityCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      document.querySelectorAll("[data-testid^='hierarchy-entity-']").length,
  );
}

function fakeDeps(engineReady: boolean | undefined, canUndo = false) {
  const calls: Record<string, unknown[]> = {};
  const record =
    (name: string) =>
    (...args: unknown[]) => {
      calls[name] ??= [];
      (calls[name] as unknown[]).push(args);
    };
  const handlers = {
    handleUndo: record("handleUndo"),
    handleRedo: record("handleRedo"),
    handleAssetUndo: record("handleAssetUndo"),
    handleAssetRedo: record("handleAssetRedo"),
    handleDeleteEntity: record("handleDeleteEntity"),
    handleDeleteEntities: record("handleDeleteEntities"),
    handleNewScene: record("handleNewScene"),
    handleLoad: record("handleLoad"),
    handleToggleAI: record("handleToggleAI"),
    handleCreateEntity: record("handleCreateEntity"),
  };
  return {
    calls,
    deps: {
      editorMode: "scene" as const,
      selectedEntityId: "e1",
      selectedIds: new Set(["e1"]),
      logState: { can_undo: canUndo, can_redo: canUndo },
      assetLogState: { can_undo: false, can_redo: false },
      engineReady,
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      handlers: handlers as any,
      onExportRust: record("onExportRust"),
    },
  };
}

function mustFind(
  commands: readonly EditorCommandDescriptor[],
  id: EditorCommandDescriptor["id"],
): EditorCommandDescriptor {
  const cmd = findEditorCommand(commands, id);
  expect(cmd, `catalog must declare ${id}`).toBeDefined();
  return cmd!;
}

test.describe("TASK-464 catalog availability (Node-side single source)", () => {
  test("engineReady=false: every descriptor unavailable and run() no-ops", () => {
    const { deps, calls } = fakeDeps(false, true);
    const commands = buildEditorCommands(deps);

    for (const cmd of commands) {
      expect(cmd.isAvailable(), `${cmd.id} must be unavailable pre-ready`).toBe(
        false,
      );
      cmd.run();
      // Explicit context target must also respect engine readiness.
      cmd.run("e1");
    }
    expect(calls).toEqual({});
  });

  test("engineReady=true (and absent default): descriptors available and run executes", () => {
    for (const ready of [true, undefined] as const) {
      const { deps, calls } = fakeDeps(ready, true);
      const commands = buildEditorCommands(deps);

      const newScene = mustFind(commands, "file.new-scene");
      expect(newScene.isAvailable()).toBe(true);
      newScene.run();
      expect(calls.handleNewScene, `engineReady=${ready}`).toHaveLength(1);

      const undo = mustFind(commands, "edit.undo");
      expect(undo.isAvailable()).toBe(true);
      undo.run();
      expect(calls.handleUndo).toHaveLength(1);
    }
  });

  test("delete context target still works post-ready when nothing is selected", () => {
    const { deps, calls } = fakeDeps(true);
    deps.selectedEntityId = null;
    deps.selectedIds = new Set<string>();
    const commands = buildEditorCommands(deps);

    const del = mustFind(commands, "edit.delete");
    // Selection-driven availability is false, but an explicit
    // context target outside the selection must still delete
    // exactly that entity (pre-existing TASK-45 semantics).
    expect(del.isAvailable()).toBe(false);
    del.run("e-target");
    expect(calls.handleDeleteEntity).toHaveLength(1);
    expect(String(calls.handleDeleteEntity![0][0])).toBe("e-target");
  });
});

test.describe("TASK-464 exact modifiers (GUI)", () => {
  test("Ctrl+Alt+N does not create a scene; Ctrl+N creates exactly one", async ({
    page,
  }) => {
    await boot(page);
    expect(await createdSceneTabCount(page)).toBe(0);

    await page.keyboard.press("Control+Alt+n");
    await page.waitForTimeout(600);
    expect(await createdSceneTabCount(page)).toBe(0);

    await page.keyboard.press("Control+n");
    await expect
      .poll(() => createdSceneTabCount(page), { timeout: 15_000 })
      .toBe(1);

    // The Alt chord stays free afterwards too (no double fire).
    await page.keyboard.press("Control+Alt+n");
    await page.waitForTimeout(600);
    expect(await createdSceneTabCount(page)).toBe(1);

    // Shift is an extra modifier too: Shift+N is not the bare-N chord.
    const entities = await hierarchyEntityCount(page);
    await page.keyboard.press("Shift+N");
    await page.waitForTimeout(400);
    expect(await hierarchyEntityCount(page)).toBe(entities);
  });

  test("Ctrl+Alt+O does not load; Ctrl+O loads (bridge spy)", async ({
    page,
  }) => {
    await boot(page);

    // The __editorTest__ accessors delegate to the same registry
    // the app calls through, so wrapping patches the real binding.
    await page.evaluate(() => {
      const w = window as unknown as {
        __editorTest__: Record<string, unknown>;
        __loadCalls?: number;
      };
      const original = w.__editorTest__.load_project as (
        ...args: unknown[]
      ) => unknown;
      w.__loadCalls = 0;
      w.__editorTest__.load_project = (...args: unknown[]) => {
        w.__loadCalls = (w.__loadCalls ?? 0) + 1;
        return original(...args);
      };
    });
    const loadCalls = () =>
      page.evaluate(
        () => (window as unknown as { __loadCalls?: number }).__loadCalls ?? 0,
      );

    await page.keyboard.press("Control+Alt+o");
    await page.waitForTimeout(600);
    expect(await loadCalls()).toBe(0);

    await page.keyboard.press("Control+o");
    await expect.poll(loadCalls, { timeout: 10_000 }).toBeGreaterThanOrEqual(1);
  });

  test("Ctrl+Shift+K does not open the palette; Ctrl+K does", async ({
    page,
  }) => {
    await boot(page);

    await page.keyboard.press("Control+Shift+k");
    await page.waitForTimeout(500);
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(
      0,
    );

    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(
      0,
    );
  });
});

test.describe("TASK-464 text fields, Play, open + cancel (GUI)", () => {
  test("typing in the palette input is not hijacked; Ctrl+A selects; Escape cancels", async ({
    page,
  }) => {
    await boot(page);
    const scenesBefore = await createdSceneTabCount(page);
    const entitiesBefore = await hierarchyEntityCount(page);

    await page.keyboard.press("Control+k");
    const input = page.locator('[data-testid="command-palette-input"]');
    await expect(input).toBeVisible({ timeout: 10_000 });
    await input.fill("abc");

    // Classic editing chord stays in the field (not a shortcut).
    await page.keyboard.press("Control+a");
    const selection = await input.evaluate((el: HTMLInputElement) => ({
      start: el.selectionStart,
      end: el.selectionEnd,
      value: el.value,
    }));
    expect(selection).toEqual({ start: 0, end: 3, value: "abc" });

    // Plain 'n' replaces the selection as text — no entity, no scene.
    await page.keyboard.type("n");
    await expect(input).toHaveValue("n");
    expect(await createdSceneTabCount(page)).toBe(scenesBefore);
    expect(await hierarchyEntityCount(page)).toBe(entitiesBefore);

    // Ctrl+Alt+n inside a text field is layout input territory
    // (AltGr): it must neither create a scene nor edit as 'n'.
    await page.keyboard.press("Control+Alt+n");
    await page.waitForTimeout(400);
    expect(await createdSceneTabCount(page)).toBe(scenesBefore);
    await expect(input).toHaveValue("n");

    // Cancel: Escape closes the palette without running anything.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(
      0,
    );
    expect(await createdSceneTabCount(page)).toBe(scenesBefore);
  });

  test("Ctrl+P enters Play and the Stop button cancels back to Scene", async ({
    page,
  }) => {
    await boot(page);

    await page.keyboard.press("Control+p");
    await expect(page.getByTestId("stop-btn")).toBeVisible({ timeout: 15_000 });

    await page.getByTestId("stop-btn").click();
    await expect(page.getByTestId("play-btn")).toBeVisible({ timeout: 15_000 });
  });

  test("Ctrl+E opens the Export modal and Escape cancels it", async ({
    page,
  }) => {
    await boot(page);

    await page.keyboard.press("Control+e");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
      {
        timeout: 5_000,
      },
    );
  });
});

test.describe("TASK-464 pre-ready keyboard parity (GUI)", () => {
  test("keyboard executes nothing before the engine is ready; works after", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    // Same deterministic wasm gate as TASK-443: hold the payload
    // so the boot window cannot expire under a slow runner.
    let releaseWasm: () => void = () => {};
    const wasmGate = new Promise<void>((resolve) => {
      releaseWasm = resolve;
    });
    await page.route("**/editor_application_bg.wasm", async (route) => {
      await wasmGate;
      await route.continue();
    });

    await page.goto("/?skip-welcome=1", { waitUntil: "commit" });
    await expect(page.getByTestId("menubar")).toBeVisible({ timeout: 30_000 });
    await expect(page.getByTestId("menubar")).toHaveAttribute(
      "data-engine-ready",
      "false",
    );
    await expect(page.getByTestId("engine-boot-status")).toBeVisible();

    // Menu and keyboard must agree: neither creates a scene nor
    // enters Play while the engine is starting.
    await page.keyboard.press("Control+n");
    await page.keyboard.press("Control+p");
    await page.waitForTimeout(500);
    await expect(page.getByTestId("menubar")).toHaveAttribute(
      "data-engine-ready",
      "false",
    );

    releaseWasm();
    await waitForEditorReady(page, 120_000);

    // Nothing was queued behind the gate: still Scene mode, no tabs.
    await expect(page.getByTestId("play-btn")).toBeVisible({ timeout: 10_000 });
    expect(await createdSceneTabCount(page)).toBe(0);

    // Post-ready the same chords work (announced Ctrl form noted
    // so the platform display stays honest if this runs on macOS).
    expect(MOD === "Ctrl" || MOD === "Cmd").toBe(true);
    await page.keyboard.press("Control+n");
    await expect
      .poll(() => createdSceneTabCount(page), { timeout: 15_000 })
      .toBe(1);
  });
});
