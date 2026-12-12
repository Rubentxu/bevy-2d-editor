/**
 * SceneApi — intent-level scene document operations (TASK-16).
 *
 * This module is the typed seam between React components and the Rust
 * `dispatch_command` binding: components express intent
 * (`sceneApi.reparent(entityId, newParentId)`) and never see the
 * `CommandEnvelope` JSON or the bridge name.
 *
 * Why a new file instead of extending `scenes.ts`: `scenes.ts` owns the
 * scene *registry* lifecycle (create/switch/delete/rename/list) over
 * dedicated WASM exports, while SceneApi owns *document commands*
 * dispatched through the gateway `dispatchCommand` path. Keeping the
 * intent surface separate matches the TASK-16 deliverable name and
 * avoids growing the registry module with an unrelated concern.
 *
 * Error route: the Rust `dispatch_command` binding *throws* a string
 * for command failures (e.g. `WouldCreateCycle`, `EntityNotFound`
 * from `processor.rs`). The gateway and `useSceneState.dispatch`
 * normalize that throw into `DispatchResult.error`, so — unlike
 * `scene_rename` (TASK-15), whose binding throws a typed object that
 * needed `SceneRenameError` — no typed throw is required here.
 * Callers branch on `result.error` and surface it, following the
 * sibling handlers in `useSceneHandlers` (`handleRename` et al.).
 *
 * This module has no runtime imports so the envelope builder can be
 * unit-tested outside the browser.
 */

import type { DispatchResult } from "./EditorGateway";

/** Dispatch seam: the gateway-backed `useSceneState.dispatch`. */
export type SceneDispatch = (envelope: object) => Promise<DispatchResult>;

export interface SceneApiDeps {
  dispatch: SceneDispatch;
  /** Current parent of an entity, or `null` when it sits at the root. */
  getCurrentParent: (entityId: string) => string | null;
}

/**
 * Exact wire shape dispatched by the legacy hand-built payload in
 * HierarchyPanel. `old_parent` is informational — the Rust processor
 * ignores it and derives the actual parent from the document — but the
 * envelope is kept byte-identical so the success path is unchanged.
 */
export interface ReparentEnvelope {
  command: {
    type: "ReparentEntity";
    entity_id: string;
    old_parent: string | null;
    new_parent: string | null;
  };
  metadata: {
    authorship: "user";
    timestamp: number;
  };
}

export function buildReparentEnvelope(
  entityId: string,
  oldParent: string | null,
  newParent: string | null,
  timestamp: number = Date.now(),
): ReparentEnvelope {
  return {
    command: {
      type: "ReparentEntity",
      entity_id: entityId,
      old_parent: oldParent,
      new_parent: newParent,
    },
    metadata: { authorship: "user", timestamp },
  };
}

export interface SceneApi {
  /**
   * Move `entityId` under `newParentId` (`null` = scene root).
   * Resolves with the dispatch result; `result.error` carries the
   * Rust rejection message (cycle, unknown id, …) when the move is
   * refused. The tree is unchanged on the error path.
   */
  reparent(
    entityId: string,
    newParentId: string | null,
  ): Promise<DispatchResult>;
}

export function createSceneApi(deps: SceneApiDeps): SceneApi {
  return {
    async reparent(entityId, newParentId) {
      const envelope = buildReparentEnvelope(
        entityId,
        deps.getCurrentParent(entityId),
        newParentId,
      );
      return deps.dispatch(envelope);
    },
  };
}
