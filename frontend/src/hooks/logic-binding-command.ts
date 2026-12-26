/**
 * TASK-485 — direct logic-binding change as ONE domain operation.
 *
 * The Inspector used to orchestrate the change itself: separate
 * SetComponentField / RemoveComponent / AddComponent dispatches,
 * each "confirmed" by polling the last rendered scene prop, with
 * best-effort compensating dispatches on failure (TASK-467). That
 * orchestration now lives here, at the dispatch boundary:
 *
 * - The change (asset_id + version together, or binding from an
 *   empty/absent component) is built as a single `Command::Batch`
 *   envelope — the existing local batch the processor applies
 *   atomically (snapshot rollback on any inner failure, TASK-479
 *   batch boundary: document-only edits, no external writes in
 *   simulation or rejection; TASK-475 validate/apply agreement).
 *   One dispatch therefore produces exactly one history entry
 *   whose inverse restores both values.
 * - Confirmation comes from the result of that same operation
 *   (`DispatchResult`): its error is rethrown verbatim, and its
 *   same-revision snapshot must show exactly one
 *   `editor.LogicBinding` carrying the requested values (the
 *   TASK-442 outcome-verification contract). No polling of the
 *   rendered scene, no compensating commands: on failure the
 *   processor leaves document, revision and history untouched
 *   and the previous binding stays visible in the section.
 *
 * This module is the link handler wiring: `useAppModeController`
 * receives these callbacks from App (which owns the scene
 * dispatch, like the canvas-move Batch handler) and passes them
 * to InspectorPanel, which keeps only the intent adaptation.
 */
import { useCallback } from "react";
import type { DispatchResult } from "./scene-state-controller";

export const LOGIC_BINDING_TYPE_ID = "editor.LogicBinding";
/** The evaluator requires an exact integer version match. */
export const LOGIC_BINDING_VERSION = 1;

type SceneDispatch = (envelope: object) => Promise<DispatchResult>;

/** Minimal structural view of the returned document snapshot. */
interface SnapshotComponent {
  type_id?: unknown;
  values?: Record<string, unknown> | null;
}
interface SnapshotEntity {
  id?: unknown;
  components?: SnapshotComponent[];
}

/**
 * Build the inner commands of the single batch that sets the
 * direct binding to `{ asset_id: recipeId, version: 1 }`:
 *
 * - no component yet (`prevValues === null`): one AddComponent;
 * - component carrying both keys: only the fields that actually
 *   differ become SetComponentField commands (re-picking the bound
 *   graph is a no-op — zero commands, zero history entries);
 * - component missing either key (e.g. added generically with
 *   empty values): SetComponentField cannot create keys, so the
 *   batch recreates the component in one operation, carrying over
 *   any unrelated keys the previous values already had.
 */
export function buildLogicBindingCommands(
  entityId: string,
  recipeId: string,
  prevValues: Record<string, unknown> | null,
): Array<Record<string, unknown>> {
  const type_id = LOGIC_BINDING_TYPE_ID;
  if (prevValues === null) {
    return [
      {
        type: "AddComponent",
        entity_id: entityId,
        type_id,
        values: { asset_id: recipeId, version: LOGIC_BINDING_VERSION },
      },
    ];
  }
  const hasAssetId = "asset_id" in prevValues;
  const hasVersion = "version" in prevValues;
  if (hasAssetId && hasVersion) {
    const commands: Array<Record<string, unknown>> = [];
    if (prevValues.asset_id !== recipeId) {
      commands.push({
        type: "SetComponentField",
        entity_id: entityId,
        type_id,
        field_path: "asset_id",
        value: recipeId,
      });
    }
    if (prevValues.version !== LOGIC_BINDING_VERSION) {
      commands.push({
        type: "SetComponentField",
        entity_id: entityId,
        type_id,
        field_path: "version",
        value: LOGIC_BINDING_VERSION,
      });
    }
    return commands;
  }
  return [
    { type: "RemoveComponent", entity_id: entityId, type_id },
    {
      type: "AddComponent",
      entity_id: entityId,
      type_id,
      values: {
        ...prevValues,
        asset_id: recipeId,
        version: LOGIC_BINDING_VERSION,
      },
    },
  ];
}

/** LogicBinding values on one entity of a returned snapshot. */
function logicBindingValuesInSnapshot(
  snapshot: unknown,
  entityId: string,
): Array<Record<string, unknown>> | null {
  if (!snapshot || typeof snapshot !== "object") return null;
  const entities = (snapshot as { entities?: unknown }).entities;
  if (!Array.isArray(entities)) return null;
  const entity = entities.find(
    (e): e is SnapshotEntity =>
      !!e && typeof e === "object" && (e as SnapshotEntity).id === entityId,
  );
  if (!entity || !Array.isArray(entity.components)) return [];
  return entity.components
    .filter((c) => c?.type_id === LOGIC_BINDING_TYPE_ID)
    .map((c) => c.values ?? {});
}

/**
 * Verify a set-binding dispatch result (TASK-442 contract): an
 * error keeps its cause verbatim (rethrown so the section reports
 * it once, honestly); a no-error result is success only when the
 * returned snapshot shows exactly one binding with the requested
 * asset_id and integer version.
 */
export function verifyLogicBindingOutcome(
  result: DispatchResult,
  entityId: string,
  recipeId: string,
): void {
  if (result.error !== undefined && result.error !== "") {
    throw new Error(result.error);
  }
  if (result.snapshot === undefined) {
    throw new Error(
      "dispatch reported success but returned no document snapshot; " +
        `logic binding on entity "${entityId}" was not verified`,
    );
  }
  const bindings = logicBindingValuesInSnapshot(result.snapshot, entityId);
  if (bindings === null || bindings.length !== 1) {
    throw new Error(
      `logic binding on entity "${entityId}" was not verified in the returned document ` +
        `(expected exactly one ${LOGIC_BINDING_TYPE_ID}, found ${bindings?.length ?? "unreadable"})`,
    );
  }
  const [values] = bindings;
  if (
    values.asset_id !== recipeId ||
    values.version !== LOGIC_BINDING_VERSION
  ) {
    throw new Error(
      `logic binding on entity "${entityId}" does not carry the requested values in the returned document ` +
        `(asset_id=${String(values.asset_id)}, version=${String(values.version)})`,
    );
  }
}

/**
 * Verify an unbind dispatch result: no error AND the returned
 * snapshot shows no LogicBinding left on the entity.
 */
export function verifyLogicBindingRemovalOutcome(
  result: DispatchResult,
  entityId: string,
): void {
  if (result.error !== undefined && result.error !== "") {
    throw new Error(result.error);
  }
  if (result.snapshot === undefined) {
    throw new Error(
      "dispatch reported success but returned no document snapshot; " +
        `logic binding removal on entity "${entityId}" was not verified`,
    );
  }
  const bindings = logicBindingValuesInSnapshot(result.snapshot, entityId);
  if (bindings === null || bindings.length !== 0) {
    throw new Error(
      `logic binding on entity "${entityId}" is still present in the returned document ` +
        `(found ${bindings?.length ?? "unreadable"})`,
    );
  }
}

export interface LogicBindingCommandHandlers {
  /**
   * Set the direct entity's logic binding as ONE batch dispatch.
   * `prevValues` are the current component values, or null when
   * the entity carries no LogicBinding component. Rejects with
   * the operation's cause; resolves only on verified success.
   */
  setLogicBinding: (
    entityId: string,
    recipeId: string,
    prevValues: Record<string, unknown> | null,
  ) => Promise<void>;
  /** Remove the direct entity's logic binding (one dispatch). */
  removeLogicBinding: (entityId: string) => Promise<void>;
}

/** Link handlers over the scene dispatch (see module header). */
export function useLogicBindingCommand(
  dispatch: SceneDispatch,
): LogicBindingCommandHandlers {
  const setLogicBinding = useCallback<
    LogicBindingCommandHandlers["setLogicBinding"]
  >(
    async (entityId, recipeId, prevValues) => {
      const commands = buildLogicBindingCommands(
        entityId,
        recipeId,
        prevValues,
      );
      if (commands.length === 0) return; // already bound as requested: no-op
      const result = await dispatch({
        command: {
          type: "Batch",
          label: `Set logic binding ${recipeId}`,
          commands,
        },
        metadata: {
          authorship: "user",
          timestamp: Date.now(),
          rationale: `Set ${LOGIC_BINDING_TYPE_ID} on ${entityId} to ${recipeId} (version ${LOGIC_BINDING_VERSION})`,
        },
      });
      verifyLogicBindingOutcome(result, entityId, recipeId);
    },
    [dispatch],
  );

  const removeLogicBinding = useCallback<
    LogicBindingCommandHandlers["removeLogicBinding"]
  >(
    async (entityId) => {
      const result = await dispatch({
        command: {
          type: "RemoveComponent",
          entity_id: entityId,
          type_id: LOGIC_BINDING_TYPE_ID,
        },
        metadata: {
          authorship: "user",
          timestamp: Date.now(),
          rationale: `Remove ${LOGIC_BINDING_TYPE_ID} from ${entityId}`,
        },
      });
      verifyLogicBindingRemovalOutcome(result, entityId);
    },
    [dispatch],
  );

  return { setLogicBinding, removeLogicBinding };
}
