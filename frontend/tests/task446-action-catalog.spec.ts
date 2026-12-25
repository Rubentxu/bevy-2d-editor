import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  buildEditorCommands,
  findEditorCommand,
  type EditorCommandDescriptor,
} from "../src/commands/editorCommands";

/**
 * TASK-446 — single catalog for actions and honest labels.
 *
 * Characterization before the fix: the File/Tools menus announced
 * Ctrl+N (New Scene), Ctrl+O (Load Project), Ctrl+E (Export Rust)
 * and Ctrl+Shift+A (AI Assistant), and the cheat sheet repeated
 * them (derived from the menus), but no keyboard handler consumed
 * any of those chords — they were dead announcements. The TASK-45
 * catalog covered only Undo/Redo/Delete; the palette declared its
 * own divergent labels ("Toggle AI Panel", "New Entity") while the
 * Hierarchy buttons said "+ Add Entity (N)".
 *
 * After the fix those five actions are catalog descriptors: menu,
 * palette, cheat sheet and keyboard all project one declaration,
 * and the chords are wired in useKeyboardShortcuts.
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

/**
 * Tabs created by the New Scene action: the catalog names them
 * `scene_<timestamp>`, and the tab strip keys them as
 * `scene-tab-scene_<timestamp>`.
 */
async function createdSceneTabCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      Array.from(document.querySelectorAll("[data-testid^='scene-tab-']")).filter(
        (el) =>
          /^scene-tab-scene_\d+$/.test(el.getAttribute("data-testid") ?? ""),
      ).length,
  );
}

function fakeDeps(mode: "scene" | "code") {
  const calls: Record<string, unknown[]> = {};
  const record =
    (name: string) =>
    (...args: unknown[]) => {
      (calls[name] ??= []).push(args);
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
      editorMode: mode,
      selectedEntityId: null,
      selectedIds: new Set<string>(),
      logState: { can_undo: false, can_redo: false },
      assetLogState: { can_undo: false, can_redo: false },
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

test.describe("TASK-446 catalog (Node-side single source)", () => {
  test("ids and primary shortcuts are unique; every descriptor is invocable", () => {
    const { deps } = fakeDeps("scene");
    const commands = buildEditorCommands(deps);

    const ids = commands.map((c) => c.id);
    expect(new Set(ids).size).toBe(ids.length);

    const shortcuts = commands
      .map((c) => c.shortcut)
      .filter((s): s is string => Boolean(s));
    expect(new Set(shortcuts).size).toBe(shortcuts.length);

    for (const cmd of commands) {
      expect(cmd.label.trim().length, `${cmd.id} label`).toBeGreaterThan(0);
      expect(typeof cmd.run, `${cmd.id} run`).toBe("function");
      expect(typeof cmd.isAvailable, `${cmd.id} isAvailable`).toBe("function");
      for (const alt of cmd.alternateShortcuts ?? []) {
        expect(shortcuts, `${cmd.id} alternate ${alt} not a primary`).not.toContain(
          alt,
        );
      }
    }
  });

  test("migrated descriptors carry the announced label+chord and run the real handler", () => {
    const { deps, calls } = fakeDeps("scene");
    const commands = buildEditorCommands(deps);

    const newScene = mustFind(commands, "file.new-scene");
    expect(newScene.label).toBe("New Scene");
    expect(newScene.shortcut).toBe("Ctrl+N");
    newScene.run();
    expect(calls.handleNewScene).toHaveLength(1);
    expect(String(calls.handleNewScene[0][0])).toMatch(/^scene_\d+$/);

    const load = mustFind(commands, "file.load");
    expect(load.label).toBe("Load Project");
    expect(load.shortcut).toBe("Ctrl+O");
    load.run();
    expect(calls.handleLoad).toHaveLength(1);

    const exp = mustFind(commands, "file.export");
    expect(exp.label).toBe("Export Rust…");
    expect(exp.shortcut).toBe("Ctrl+E");
    exp.run();
    expect(calls.onExportRust).toHaveLength(1);

    const ai = mustFind(commands, "view.toggle-ai");
    expect(ai.label).toBe("AI Assistant");
    expect(ai.shortcut).toBe("Ctrl+Shift+A");
    ai.run();
    expect(calls.handleToggleAI).toHaveLength(1);
  });

  test("edit.new-entity uses the Hierarchy term and gates on scene mode", () => {
    const sceneFake = fakeDeps("scene");
    const sceneCmd = mustFind(
      buildEditorCommands(sceneFake.deps),
      "edit.new-entity",
    );
    expect(sceneCmd.label).toBe("Add Entity");
    expect(sceneCmd.shortcut).toBe("N");
    expect(sceneCmd.isAvailable()).toBe(true);
    sceneCmd.run();
    expect(sceneFake.calls.handleCreateEntity).toHaveLength(1);

    const codeFake = fakeDeps("code");
    const codeCmd = mustFind(
      buildEditorCommands(codeFake.deps),
      "edit.new-entity",
    );
    expect(codeCmd.isAvailable()).toBe(false);
    codeCmd.run();
    expect(codeFake.calls.handleCreateEntity).toBeUndefined();
  });
});

test.describe("TASK-446 chords are operative (GUI)", () => {
  test("Ctrl+E opens the Export Rust modal; Ctrl+Shift+A toggles the AI panel", async ({
    page,
  }) => {
    await boot(page);

    // Ctrl+E — File menu announces it; the key must open the modal.
    await page.keyboard.press("Control+e");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(0, {
      timeout: 5_000,
    });

    // Ctrl+Shift+A — Tools menu announces it; the key must toggle.
    const title = page.locator(".ai-panel-title");
    const wasVisible = await title.isVisible().catch(() => false);
    await page.keyboard.press("Control+Shift+a");
    if (wasVisible) {
      await expect(title).toBeHidden({ timeout: 10_000 });
    } else {
      await expect(title).toBeVisible({ timeout: 10_000 });
      await expect(title).toHaveText("AI Assistant");
    }
    await page.keyboard.press("Control+Shift+a");
    if (wasVisible) {
      await expect(title).toBeVisible({ timeout: 10_000 });
    } else {
      await expect(title).toBeHidden({ timeout: 10_000 });
    }
  });

  test("Ctrl+N creates a scene — also from a focused text input", async ({
    page,
  }) => {
    await boot(page);

    await page.keyboard.press("Control+n");
    await expect
      .poll(() => createdSceneTabCount(page), { timeout: 15_000 })
      .toBe(1);

    // Focal shortcut: with focus inside the palette search input the
    // advertised chord must still run (before the typing guard).
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 10_000,
    });
    const focused = await page.evaluate(
      () => document.activeElement?.getAttribute("data-testid") ?? "",
    );
    expect(focused).toBe("command-palette-input");

    await page.keyboard.press("Control+n");
    await expect
      .poll(() => createdSceneTabCount(page), { timeout: 15_000 })
      .toBe(2);
    await page.keyboard.press("Escape");
  });

  test("menu, cheat sheet and palette announce the same label+chord (Export Rust)", async ({
    page,
  }) => {
    await boot(page);

    // Menu surface.
    await page.click('[data-testid="menu-file"] .menu-trigger');
    const menuItem = page.getByRole("menuitem", { name: /Export Rust/ });
    await expect(menuItem).toBeVisible({ timeout: 10_000 });
    const menuText = (await menuItem.textContent()) ?? "";
    expect(menuText).toContain(`${MOD}+E`);
    await page.keyboard.press("Escape");

    // Cheat-sheet surface (derived from the same catalogs).
    await page.click('[data-testid="menu-help"] .menu-trigger');
    await page.getByRole("menuitem", { name: /Cheat Sheet/ }).click();
    await expect(page.locator('[data-testid="cheat-sheet"]')).toBeVisible({
      timeout: 10_000,
    });
    const rows = await page.evaluate(() =>
      Array.from(
        document.querySelectorAll('[data-testid^="cheat-sheet-row-"]'),
      ).map((row) => ({
        label:
          row.querySelector(".cheat-sheet-row-label")?.textContent?.trim() ??
          "",
        keys: Array.from(row.querySelectorAll("kbd"))
          .map((k) => k.textContent ?? "")
          .join("+"),
      })),
    );
    const exportRow = rows.find((r) => r.keys === `${MOD}+E`);
    expect(exportRow, `cheat rows: ${JSON.stringify(rows)}`).toBeDefined();
    expect(exportRow!.label).toBe("Export Rust…");
    // New Scene is taught with its now-wired chord too.
    expect(rows.some((r) => r.keys === `${MOD}+N` && r.label === "New Scene")).toBe(
      true,
    );
    await page.keyboard.press("Escape");

    // Palette surface projects the descriptor shortcut.
    await page.keyboard.press("Control+k");
    await page
      .locator('[data-testid="command-palette-input"]')
      .fill("export rust");
    const item = page.locator('[data-testid="command-palette-item-file.export"]');
    await expect(item).toHaveCount(1);
    await expect(item).toContainText("Export Rust");
    await expect(item).toContainText(`${MOD}+E`);
    await page.keyboard.press("Escape");
  });
});
