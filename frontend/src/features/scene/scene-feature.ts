/**
 * Scene feature slice — TASK-26 first vertical slice.
 *
 * Owns exactly ONE use case (rename a scene in the registry, then
 * refresh the scenes list) behind a small `SceneFeature` surface, so
 * the scene capability no longer depends on the global handlers bag
 * (`useSceneHandlers`) for this flow. The composition root builds a
 * single instance via `createSceneFeature` and hands it to AppShell;
 * the bag's legacy `handleRenameScene` delegates to the same instance.
 * Every other handler stays in the bag untouched.
 *
 * Dependencies are injected at the typed service seam
 * (`services/scenes.ts` — TASK-15 `sceneRename`, whose binding throws
 * a typed `SceneRenameError`), never imported from the bridge and
 * never touched through `window.*` (TASK-19 fitness). No React, no
 * state library: the factory is stateless, so App recreation is a
 * non-issue and the same instance can serve both surfaces.
 *
 * Semantics are byte-identical to the previous inline handler in
 * `useSceneHandlers`: `await renameScene(...)`, then
 * `await refreshScenes()`. Nothing is caught here — a
 * `SceneRenameError` (or any refresh failure) propagates to the
 * caller exactly as before, and refresh only runs after a
 * successful rename. Input trimming stays where it always was
 * (`SceneTabs.commitRename`).
 */
export interface SceneFeatureDeps {
  /** Typed registry service (TASK-15 `sceneRename`); resolves the new name. */
  renameScene: (id: string, newName: string) => Promise<string>;
  /**
   * Re-read the scenes registry into UI state (`useScenes.refresh`,
   * TASK-493: resolves with the published observation; this seam
   * ignores the value, so any resolution type is accepted).
   */
  refreshScenes: () => Promise<unknown>;
}

/** Small handler surface AppShell receives for this feature. */
export interface SceneFeature {
  renameScene(id: string, newName: string): Promise<void>;
}

/** Build the scene feature from its injected service seam. */
export function createSceneFeature(deps: SceneFeatureDeps): SceneFeature {
  return {
    async renameScene(id, newName) {
      await deps.renameScene(id, newName);
      await deps.refreshScenes();
    },
  };
}
