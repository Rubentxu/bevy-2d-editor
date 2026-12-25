import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * TASK-16 — SceneApi reparent.
 *
 * AC1: HierarchyPanel receives `onReparent(id, parent)` and the real path
 * goes through the typed SceneApi (no envelope knowledge in the panel).
 * AC2: cycle / nonexistent-id errors surface in the UI (error toast);
 *      if the error were swallowed, the cycle test below fails.
 * AC3: no `bridge-call` import and no `window as any` in HierarchyPanel.
 *
 * The envelope assertions pin the exact legacy wire format produced by
 * the old hand-built payload in HierarchyPanel (#211):
 *   { command: { type: "ReparentEntity", entity_id, old_parent, new_parent },
 *     metadata: { authorship: "user", timestamp } }
 */

function hierarchySource(): string {
  return readFileSync(
    join(process.cwd(), "src/components/HierarchyPanel.tsx"),
    "utf8",
  );
}

test.describe("TASK-16 SceneApi reparent", { tag: ["@domain"] }, () => {
  // ── Source guards (AC3) — Node-only, no browser needed ──────────────────

  test("HierarchyPanel has no bridge-call, dispatch_command or window-as-any", () => {
    const source = hierarchySource();
    expect(source).not.toContain("bridge-call");
    expect(source).not.toContain("callBridge");
    expect(source).not.toContain("dispatch_command");
    expect(source).not.toContain("window as any");
    expect(source).not.toContain("ReparentEntity");
  });

  test("HierarchyPanel receives onReparent and delegates drops to it (AC1)", () => {
    const source = hierarchySource();
    expect(source).toContain("onReparent");
  });

  // ── SceneApi envelope (no behavior change on the wire) ──────────────────

  test("buildReparentEnvelope matches legacy wire format (to parent)", async () => {
    const api = await import("../src/services/scene-api");
    const envelope = api.buildReparentEnvelope(
      "ent-1",
      null,
      "ent-2",
      1_700_000_000_000,
    );
    expect(envelope).toEqual({
      command: {
        type: "ReparentEntity",
        entity_id: "ent-1",
        old_parent: null,
        new_parent: "ent-2",
      },
      metadata: { authorship: "user", timestamp: 1_700_000_000_000 },
    });
  });

  test("buildReparentEnvelope matches legacy wire format (to root)", async () => {
    const api = await import("../src/services/scene-api");
    const envelope = api.buildReparentEnvelope(
      "ent-1",
      "ent-2",
      null,
      1_700_000_000_000,
    );
    expect(envelope).toEqual({
      command: {
        type: "ReparentEntity",
        entity_id: "ent-1",
        old_parent: "ent-2",
        new_parent: null,
      },
      metadata: { authorship: "user", timestamp: 1_700_000_000_000 },
    });
  });

  test("SceneApi.reparent sends intent through dispatch and propagates errors", async () => {
    const api = await import("../src/services/scene-api");
    const seen: unknown[] = [];
    const okApi = api.createSceneApi({
      dispatch: async (envelope: object) => {
        seen.push(envelope);
        return { snapshot: {} };
      },
      getCurrentParent: () => "old-1",
    });
    const ok = await okApi.reparent("ent-1", "ent-2");
    expect(ok.error).toBeUndefined();
    expect(seen).toHaveLength(1);
    const sent = seen[0] as {
      command: Record<string, unknown>;
      metadata: Record<string, unknown>;
    };
    expect(sent.command).toEqual({
      type: "ReparentEntity",
      entity_id: "ent-1",
      old_parent: "old-1",
      new_parent: "ent-2",
    });
    expect(sent.metadata.authorship).toBe("user");
    expect(typeof sent.metadata.timestamp).toBe("number");

    // Error propagation: a cycle error must reach the caller, not vanish.
    const errApi = api.createSceneApi({
      dispatch: async () => ({ error: "WouldCreateCycle: a" }),
      getCurrentParent: () => null,
    });
    const failed = await errApi.reparent("a", "b");
    expect(failed.error).toContain("WouldCreateCycle");
  });

  // ── Real-browser drag paths (entity-drag-drop.spec.ts pattern) ──────────

  async function fireDragAndDrop(
    page: import("@playwright/test").Page,
    sourceSelector: string,
    targetSelector: string,
  ) {
    await page.locator(sourceSelector).dispatchEvent("dragstart");
    await page.waitForFunction(
      (sel: string) =>
        document.querySelector(sel)?.classList.contains("dragging"),
      sourceSelector,
      { timeout: 5000 },
    );
    await page.locator(targetSelector).dispatchEvent("dragover");
    await page.locator(targetSelector).dispatchEvent("drop");
    await page.locator(sourceSelector).dispatchEvent("dragend");
  }

  async function loadScene(
    page: import("@playwright/test").Page,
    sceneId: string,
    entities: unknown[],
  ) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.dispatch_command === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(
      ({ id, ents }) =>
        (window as any).__editorTest__.load_scene_json(
          JSON.stringify({
            version: "0.1",
            scene_id: id,
            name: "TASK-16",
            entities: ents,
          }),
        ),
      { id: sceneId, ents: entities },
    );
    await page.waitForTimeout(600);
  }

  async function snapshotEntities(page: import("@playwright/test").Page) {
    return page.evaluate(() => {
      const s = (window as any).__editorTest__.get_scene_snapshot?.();
      return s ? JSON.parse(s).entities : [];
    });
  }

  test("drag entity onto sibling reparents through SceneApi", async ({ page }) => {
    await loadScene(page, "task16-parent", [
      { id: "t16-e1", name: "One", parent: null, components: [] },
      { id: "t16-e2", name: "Two", parent: null, components: [] },
      { id: "t16-e3", name: "Three", parent: "t16-e1", components: [] },
    ]);
    await fireDragAndDrop(
      page,
      '[data-testid="hierarchy-entity-t16-e3"]',
      '[data-testid="hierarchy-entity-t16-e2"]',
    );
    await page.waitForTimeout(500);
    const entities = await snapshotEntities(page);
    expect(
      entities.find((e: any) => e.id === "t16-e3")?.parent,
    ).toBe("t16-e2");

    // Undo must revert through the inverse the processor recorded for
    // the SceneApi-dispatched envelope (snapshot-of-tree evidence).
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await page.waitForTimeout(500);
    const undone = await snapshotEntities(page);
    expect(undone.find((e: any) => e.id === "t16-e3")?.parent).toBe("t16-e1");
  });

  test("drag entity onto root zone reparents to root", async ({ page }) => {
    await loadScene(page, "task16-root", [
      { id: "t16-r1", name: "Parent", parent: null, components: [] },
      { id: "t16-r2", name: "Child", parent: "t16-r1", components: [] },
    ]);
    await fireDragAndDrop(
      page,
      '[data-testid="hierarchy-entity-t16-r2"]',
      ".hierarchy-root-zone",
    );
    await page.waitForTimeout(500);
    const entities = await snapshotEntities(page);
    expect(
      entities.find((e: any) => e.id === "t16-r2")?.parent,
    ).toBeUndefined();
  });

  test("invalid cycle drag surfaces an actionable error toast and keeps the tree", async ({
    page,
  }) => {
    await loadScene(page, "task16-cycle", [
      { id: "t16-a", name: "A", parent: null, components: [] },
      { id: "t16-b", name: "B", parent: "t16-a", components: [] },
    ]);
    // A onto its own descendant B would create a cycle. The Rust
    // processor rejects it (WouldCreateCycle); the UI must say so.
    // If the error were swallowed this assertion times out and fails.
    await fireDragAndDrop(
      page,
      '[data-testid="hierarchy-entity-t16-a"]',
      '[data-testid="hierarchy-entity-t16-b"]',
    );
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 10_000 });
    await expect(toast).toContainText("Reparent failed");

    const entities = await snapshotEntities(page);
    expect(
      entities.find((e: any) => e.id === "t16-a")?.parent,
    ).toBeUndefined();
    expect(entities.find((e: any) => e.id === "t16-b")?.parent).toBe("t16-a");
  });
});
