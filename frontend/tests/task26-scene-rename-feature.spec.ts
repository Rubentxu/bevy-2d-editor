import { test, expect } from "@playwright/test";
import {
  createSceneFeature,
  type SceneFeatureDeps,
} from "../src/features/scene/scene-feature";

/**
 * TASK-26 — browser-free equivalence proof for the scene-rename slice.
 *
 * Follows the TASK-17 idiom (recording fake at the seam, no `page`
 * fixture): the seam here is the feature's injected service deps
 * (`renameScene` = typed `services/scenes.ts` service, TASK-15;
 * `refreshScenes` = `useScenes.refresh`). The fake is kept inline in
 * this file (task26-prefixed) so parallel spec work cannot collide.
 *
 * Equivalence oracle: `legacyRenameScene` below reproduces the
 * pre-slice handler body from `useSceneHandlers.handleRenameScene`
 * verbatim (`await rename; await refresh`, nothing caught). Every
 * scenario asserts the feature and the legacy body produce identical
 * call sequences and identical rejection identity.
 *
 * Real-bridge complement: `task26-scene-rename.spec.ts` (UI path,
 * @persistence) — written and run green before the slice moved.
 *
 * Run (Node-only, no browser):
 *   npx playwright test tests/task26-scene-rename-feature.spec.ts \
 *     --config=playwright.domain.config.ts
 */

interface RecordedCall {
  fn: "renameScene" | "refreshScenes";
  args: unknown[];
}

interface FakeOptions {
  renameError?: unknown;
  refreshError?: unknown;
}

function makeRecordingDeps(options: FakeOptions = {}): {
  deps: SceneFeatureDeps;
  calls: RecordedCall[];
} {
  const calls: RecordedCall[] = [];
  const deps: SceneFeatureDeps = {
    renameScene: async (id: string, newName: string) => {
      calls.push({ fn: "renameScene", args: [id, newName] });
      if (options.renameError !== undefined) throw options.renameError;
      return newName;
    },
    refreshScenes: async () => {
      calls.push({ fn: "refreshScenes", args: [] });
      if (options.refreshError !== undefined) throw options.refreshError;
    },
  };
  return { deps, calls };
}

/** Pre-slice handler body, copied verbatim as the equivalence oracle. */
async function legacyRenameScene(
  deps: SceneFeatureDeps,
  id: string,
  newName: string,
): Promise<void> {
  await deps.renameScene(id, newName);
  await deps.refreshScenes();
}

async function settle(promise: Promise<void>): Promise<{
  status: "resolved" | "rejected";
  error?: unknown;
}> {
  try {
    await promise;
    return { status: "resolved" };
  } catch (error) {
    return { status: "rejected", error };
  }
}

test.describe(
  "TASK-26 scene rename feature (recording fake)",
  {
    tag: ["@domain"],
  },
  () => {
    test("success: rename args pass through, refresh runs after, identical to legacy", async () => {
      const featureFake = makeRecordingDeps();
      const legacyFake = makeRecordingDeps();
      const feature = createSceneFeature(featureFake.deps);

      const featureOutcome = await settle(
        feature.renameScene("Task26Before", "Task26After"),
      );
      const legacyOutcome = await settle(
        legacyRenameScene(legacyFake.deps, "Task26Before", "Task26After"),
      );

      expect(featureOutcome.status).toBe("resolved");
      expect(legacyOutcome.status).toBe("resolved");
      expect(featureFake.calls).toEqual([
        { fn: "renameScene", args: ["Task26Before", "Task26After"] },
        { fn: "refreshScenes", args: [] },
      ]);
      expect(featureFake.calls).toEqual(legacyFake.calls);
    });

    test("typed rename failure propagates identically and refresh is skipped", async () => {
      // Structural stand-in for the TASK-15 `SceneRenameError` thrown by
      // the real service (importing services/scenes.ts would drag the
      // gateway/browser chain into this Node-only spec).
      const typedError = Object.assign(new Error("scene not found"), {
        name: "SceneRenameError",
        code: "NOT_FOUND",
      });

      const featureFake = makeRecordingDeps({ renameError: typedError });
      const legacyFake = makeRecordingDeps({ renameError: typedError });
      const feature = createSceneFeature(featureFake.deps);

      const featureOutcome = await settle(
        feature.renameScene("missing-id", "New Name"),
      );
      const legacyOutcome = await settle(
        legacyRenameScene(legacyFake.deps, "missing-id", "New Name"),
      );

      expect(featureOutcome.status).toBe("rejected");
      expect(featureOutcome.error).toBe(typedError);
      expect(legacyOutcome.error).toBe(typedError);
      expect(featureFake.calls).toEqual([
        { fn: "renameScene", args: ["missing-id", "New Name"] },
      ]);
      expect(featureFake.calls).toEqual(legacyFake.calls);
    });

    test("generic rename failure propagates identically and refresh is skipped", async () => {
      const boom = new Error("bridge unavailable");

      const featureFake = makeRecordingDeps({ renameError: boom });
      const legacyFake = makeRecordingDeps({ renameError: boom });
      const feature = createSceneFeature(featureFake.deps);

      const featureOutcome = await settle(
        feature.renameScene("scene-1", "Renamed"),
      );
      const legacyOutcome = await settle(
        legacyRenameScene(legacyFake.deps, "scene-1", "Renamed"),
      );

      expect(featureOutcome).toEqual({ status: "rejected", error: boom });
      expect(legacyOutcome).toEqual({ status: "rejected", error: boom });
      expect(featureFake.calls).toEqual(legacyFake.calls);
      expect(featureFake.calls).toHaveLength(1);
    });

    test("refresh failure propagates after exactly one rename call", async () => {
      const refreshBoom = new Error("list_scenes_extended failed");

      const featureFake = makeRecordingDeps({ refreshError: refreshBoom });
      const legacyFake = makeRecordingDeps({ refreshError: refreshBoom });
      const feature = createSceneFeature(featureFake.deps);

      const featureOutcome = await settle(
        feature.renameScene("scene-1", "Renamed"),
      );
      const legacyOutcome = await settle(
        legacyRenameScene(legacyFake.deps, "scene-1", "Renamed"),
      );

      expect(featureOutcome).toEqual({
        status: "rejected",
        error: refreshBoom,
      });
      expect(legacyOutcome).toEqual({ status: "rejected", error: refreshBoom });
      expect(featureFake.calls).toEqual(legacyFake.calls);
      expect(featureFake.calls.map((c) => c.fn)).toEqual([
        "renameScene",
        "refreshScenes",
      ]);
    });

    test("no trimming or validation inside the feature (caller owns it, as before)", async () => {
      const { deps, calls } = makeRecordingDeps();
      const feature = createSceneFeature(deps);

      const outcome = await settle(
        feature.renameScene("scene-1", "  padded  "),
      );

      expect(outcome.status).toBe("resolved");
      expect(calls[0]).toEqual({
        fn: "renameScene",
        args: ["scene-1", "  padded  "],
      });
    });
  },
);
