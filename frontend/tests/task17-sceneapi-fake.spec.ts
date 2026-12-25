import { test, expect } from "@playwright/test";
import {
  buildReparentEnvelope,
  createSceneApi,
  type SceneApi,
} from "../src/services/scene-api";
import {
  createFakeSceneApi,
  createRecordingDispatch,
} from "./helpers/scene-api-fake";

/**
 * TASK-17 — recording fake SceneApi (browser-free).
 *
 * AC1: loading seam, error, undo, and reparent proven without opening
 * a browser, using the fake in `tests/helpers/scene-api-fake.ts`.
 * AC2: the fake is type-checked against the real `SceneApi` contract.
 *      The binding gate is an explicit-files tsc run (the default
 *      `npx tsc --noEmit` only covers `src`):
 *        npx tsc --noEmit --strict --target ES2022 --module ESNext \
 *          --moduleResolution bundler --esModuleInterop --skipLibCheck \
 *          --forceConsistentCasingInFileNames \
 *          tests/helpers/scene-api-fake.ts \
 *          tests/task17-sceneapi-fake.spec.ts
 *      Mutating the `SceneApi` signature in `src/services/scene-api.ts`
 *      makes that command fail on the fake (see TASK-17 report).
 * AC3: the real-bridge Playwright specs (`task16-sceneapi-reparent`,
 *      `entity-drag-drop`) remain the complementary proof and are not
 *      substituted by anything here.
 *
 * Characterized boundaries (do not over-claim from these tests):
 * - Undo lives OUTSIDE `SceneApi` (`handleUndo` -> `window.__editorTest__.undo()` ->
 *   WASM op log -> `scene.refresh()`). The fake's `undo()` proves only
 *   the dispatch-level inverse-envelope replay and parent restore.
 *   Op-log inversion, refresh, and selection clearing stay covered
 *   only by the real-bridge specs.
 * - Loading: `handleReparent` has no loading flag; it awaits the
 *   dispatch promise and branches on `result.error`. These tests prove
 *   the pending -> settled transition at that async seam (fake call
 *   state and, through the real adapter, dispatch state) — no UI
 *   loading state is asserted because none exists in the real handler.
 *
 * Run (Node-only, no `page` fixture anywhere in this file):
 *   npx playwright test tests/task17-sceneapi-fake.spec.ts \
 *     --config=playwright.domain.config.ts
 */

const FIXED_NOW = 1_700_000_000_000;

test.describe("TASK-17 SceneApi recording fake", { tag: ["@domain"] }, () => {
  test("fake is assignable to the real SceneApi contract", async () => {
    const fake = createFakeSceneApi({ now: () => FIXED_NOW });
    const api: SceneApi = fake.asSceneApi();
    expect(typeof api.reparent).toBe("function");
    const result = await api.reparent("ent-1", null);
    expect(result.error).toBeUndefined();
    expect(fake.calls).toHaveLength(1);
  });

  test("reparent to parent records exact envelope and applies scripted snapshot", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-1": null, "ent-2": null },
      now: () => FIXED_NOW,
    });
    const snapshot = { entities: [{ id: "ent-1", parent: "ent-2" }] };
    fake.queueSuccess(snapshot);

    const result = await fake.reparent("ent-1", "ent-2");

    expect(result.error).toBeUndefined();
    expect(result.snapshot).toEqual(snapshot);
    expect(fake.calls).toHaveLength(1);
    const call = fake.calls[0];
    expect(call.entityId).toBe("ent-1");
    expect(call.newParentId).toBe("ent-2");
    expect(call.oldParentId).toBeNull();
    expect(call.envelope).toEqual(
      buildReparentEnvelope("ent-1", null, "ent-2", FIXED_NOW),
    );
    expect(call.envelope).toEqual({
      command: {
        type: "ReparentEntity",
        entity_id: "ent-1",
        old_parent: null,
        new_parent: "ent-2",
      },
      metadata: { authorship: "user", timestamp: FIXED_NOW },
    });
    expect(call.state).toBe("settled");
    expect(call.result).toBe(result);
    expect(fake.getParent("ent-1")).toBe("ent-2");
  });

  test("reparent to root records null new_parent envelope", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-1": "ent-2" },
      now: () => FIXED_NOW,
    });

    const result = await fake.reparent("ent-1", null);

    expect(result.error).toBeUndefined();
    expect(fake.calls[0].envelope).toEqual({
      command: {
        type: "ReparentEntity",
        entity_id: "ent-1",
        old_parent: "ent-2",
        new_parent: null,
      },
      metadata: { authorship: "user", timestamp: FIXED_NOW },
    });
    expect(fake.getParent("ent-1")).toBeNull();
  });

  test("cycle error resolves as result.error and leaves tree unchanged", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-a": null, "ent-b": "ent-a" },
      now: () => FIXED_NOW,
    });
    fake.queueError("WouldCreateCycle: ent-a");

    // Must RESOLVE with the error (gateway-normalized shape), never
    // reject and never swallow it into a success-looking result.
    const result = await fake.reparent("ent-a", "ent-b");

    expect(result.error).toContain("WouldCreateCycle");
    expect(fake.getParent("ent-a")).toBeNull();
    expect(fake.getParent("ent-b")).toBe("ent-a");
    expect(fake.canUndo).toBe(false);
    expect(fake.calls[0].state).toBe("settled");
    expect(fake.calls[0].result?.error).toContain("WouldCreateCycle");
  });

  test("unknown-id error resolves as result.error without parent change", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-1": "ent-2" },
      now: () => FIXED_NOW,
    });
    fake.queueError("EntityNotFound: ghost");

    const result = await fake.reparent("ghost", "ent-1");

    expect(result.error).toContain("EntityNotFound");
    expect(fake.getParent("ent-1")).toBe("ent-2");
    expect(fake.canUndo).toBe(false);
  });

  test("error reaches the handler error branch; success does not toast", async () => {
    // Mirrors useSceneHandlers.handleReparent (await reparent, then
    // `if (result.error) addToast(...)`) at the exact seam the
    // component uses. The real handler + toast UI stay covered by the
    // task16 real-bridge cycle spec.
    const toasts: string[] = [];
    const handleReparentLike = async (
      api: SceneApi,
      entityId: string,
      newParent: string | null,
    ) => {
      const result = await api.reparent(entityId, newParent);
      if (result.error) toasts.push(`Reparent failed: ${result.error}`);
      return result;
    };

    const fake = createFakeSceneApi({ now: () => FIXED_NOW });
    fake.queueError("WouldCreateCycle: ent-a");
    await handleReparentLike(fake.asSceneApi(), "ent-a", "ent-b");
    expect(toasts).toEqual(["Reparent failed: WouldCreateCycle: ent-a"]);

    fake.queueSuccess({ entities: [] });
    await handleReparentLike(fake.asSceneApi(), "ent-a", null);
    expect(toasts).toHaveLength(1);
  });

  test("pending dispatch is observable before settle, then resolves", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-1": null, "ent-2": null },
      now: () => FIXED_NOW,
    });
    const deferred = fake.queueDeferred();

    let settledFlag = false;
    const promise = fake.reparent("ent-1", "ent-2");
    void promise.then(() => {
      settledFlag = true;
    });

    // Loading seam: the call is recorded and pending, the tree has
    // not moved yet, and the returned promise has not settled.
    expect(fake.calls).toHaveLength(1);
    expect(fake.calls[0].state).toBe("pending");
    expect(fake.getParent("ent-1")).toBeNull();
    await new Promise((r) => setTimeout(r, 0));
    expect(settledFlag).toBe(false);
    expect(deferred.settled).toBe(false);

    const snapshot = { entities: [{ id: "ent-1", parent: "ent-2" }] };
    deferred.resolve({ snapshot });
    const result = await promise;

    expect(settledFlag).toBe(true);
    expect(result.snapshot).toEqual(snapshot);
    expect(fake.calls[0].state).toBe("settled");
    expect(fake.getParent("ent-1")).toBe("ent-2");
  });

  test("undo after reparent restores prior parent via inverse envelope", async () => {
    // Dispatch-level contract only: real undo additionally runs the
    // WASM op log and `scene.refresh()` (see header). What must hold
    // at this seam: the inverse envelope moves the entity back to the
    // exact parent recorded before the successful reparent.
    const fake = createFakeSceneApi({
      parents: { "ent-3": "ent-1", "ent-1": null, "ent-2": null },
      now: () => FIXED_NOW,
    });

    await fake.reparent("ent-3", "ent-2");
    expect(fake.getParent("ent-3")).toBe("ent-2");
    expect(fake.canUndo).toBe(true);
    expect(fake.undoDepth).toBe(1);

    const undone = await fake.undo();

    expect(undone.error).toBeUndefined();
    expect(fake.getParent("ent-3")).toBe("ent-1");
    expect(fake.canUndo).toBe(false);
    expect(fake.undoCalls).toHaveLength(1);
    expect(fake.undoCalls[0].restoredParentId).toBe("ent-1");
    expect(fake.undoCalls[0].inverseEnvelope).toEqual(
      buildReparentEnvelope("ent-3", "ent-2", "ent-1", FIXED_NOW),
    );
    expect(fake.undoCalls[0].inverseEnvelope.command).toEqual({
      type: "ReparentEntity",
      entity_id: "ent-3",
      old_parent: "ent-2",
      new_parent: "ent-1",
    });
  });

  test("undo with empty stack fails locally without mutating parents", async () => {
    const fake = createFakeSceneApi({
      parents: { "ent-1": "ent-2" },
      now: () => FIXED_NOW,
    });

    const result = await fake.undo();

    expect(result.error).toBeDefined();
    expect(fake.getParent("ent-1")).toBe("ent-2");
    expect(fake.undoCalls).toHaveLength(0);
  });

  test("deferred rejection propagates instead of being swallowed", async () => {
    const fake = createFakeSceneApi({ now: () => FIXED_NOW });
    const deferred = fake.queueDeferred();
    const promise = fake.reparent("ent-1", "ent-2");
    deferred.reject(new Error("dispatch exploded"));

    await expect(promise).rejects.toThrow("dispatch exploded");
    expect(fake.calls[0].state).toBe("settled");
    expect(fake.calls[0].result).toBeUndefined();
    expect(fake.canUndo).toBe(false);
  });

  test("real createSceneApi + recording dispatch records exact envelope", async () => {
    const recording = createRecordingDispatch();
    const snapshot = { entities: [{ id: "ent-1", parent: "ent-2" }] };
    recording.queueSuccess(snapshot);
    const api = createSceneApi({
      dispatch: recording.dispatch,
      getCurrentParent: () => "old-1",
    });

    const result = await api.reparent("ent-1", "ent-2");

    expect(result.error).toBeUndefined();
    expect(result.snapshot).toEqual(snapshot);
    expect(recording.envelopes).toHaveLength(1);
    expect(recording.envelopes[0].command).toEqual({
      type: "ReparentEntity",
      entity_id: "ent-1",
      old_parent: "old-1",
      new_parent: "ent-2",
    });
    expect(recording.envelopes[0].metadata.authorship).toBe("user");
    expect(typeof recording.envelopes[0].metadata.timestamp).toBe("number");
  });

  test("real adapter + recording dispatch propagates scripted error", async () => {
    const recording = createRecordingDispatch();
    recording.queueError("WouldCreateCycle: a");
    const api = createSceneApi({
      dispatch: recording.dispatch,
      getCurrentParent: () => null,
    });

    const result = await api.reparent("a", "b");

    expect(result.error).toContain("WouldCreateCycle");
    expect(recording.envelopes).toHaveLength(1);
    expect(recording.calls[0].result?.error).toContain("WouldCreateCycle");
  });

  test("real adapter exposes pending to resolved at the dispatch seam", async () => {
    const recording = createRecordingDispatch();
    const deferred = recording.queueDeferred();
    const api = createSceneApi({
      dispatch: recording.dispatch,
      getCurrentParent: () => null,
    });

    const promise = api.reparent("ent-1", "ent-2");
    expect(recording.calls).toHaveLength(1);
    expect(recording.calls[0].state).toBe("pending");

    deferred.resolve({ snapshot: { entities: [] } });
    const result = await promise;

    expect(result.error).toBeUndefined();
    expect(recording.calls[0].state).toBe("settled");
  });
});
