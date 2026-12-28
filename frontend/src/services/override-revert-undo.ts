/**
 * TASK-699 (R26 b08): undo of an Inspector override revert, bound to
 * the revert's own history entry.
 *
 * Before this lane the Inspector called a prop callback nobody wired
 * (`onUndoOverrideRevert` was never passed by useAppModeController)
 * and otherwise fell back to the raw scene `undo` binding through
 * `getBridgeFn("undo")?.()`. That fallback had two defects: with the
 * binding absent the optional call silently succeeded (the banner
 * cleared and success was confirmed while nothing ran), and the raw
 * undo consumes whatever sits on top of the OperationLog — so any
 * operation interleaved between the revert and the Undo click was
 * undone instead of the revert.
 *
 * This service binds the revert to its history identity. Right after
 * a revert dispatch lands, `captureRevertBinding` records the scene
 * revision plus the operation-log position (size/cursor, whose top
 * entry is the revert). `undoBoundRevert` then:
 *
 * 1. refuses to run at all without a captured binding
 *    (`revert_binding_missing`) — never a silent no-op success;
 * 2. re-reads the current revision/log and refuses on any drift
 *    (`revert_binding_conflict`) without calling undo, so an
 *    interleaved operation is never consumed by mistake;
 * 3. runs the existing attributed undo of the gateway
 *    (`undoScene`, TASK-509: the operation's own snapshot/revision/
 *    log captured by the core, failures typed and never retried)
 *    and credits success only when the returned log is exactly one
 *    step back from the bound cursor (or, on the legacy lane where
 *    the gateway explicitly reports revision/log as unknown, when
 *    the pre-flight binding check passed).
 *
 * Every failure outcome carries `applied` so callers do not retry
 * blindly: the Inspector keeps the revert banner on failure and the
 * stale binding makes any retry conflict instead of undoing the
 * next operation.
 */
import {
  getEditorGateway,
  type UndoRedoLogState,
  type UndoRedoResult,
} from "./EditorGateway";

/** History identity of one landed revert operation. */
export interface RevertHistoryBinding {
  /** Scene revision token right after the revert (`null` on bridges without the revision binding). */
  revision: string | null;
  /** Operation-log size right after the revert. */
  logSize: number;
  /** Operation-log cursor right after the revert (top entry = the revert). */
  logCursor: number;
}

export const REVERT_BINDING_MISSING_CODE = "revert_binding_missing";
export const REVERT_BINDING_CONFLICT_CODE = "revert_binding_conflict";
export const REVERT_BINDING_UNAVAILABLE_CODE = "revert_binding_unavailable";
export const REVERT_UNDO_ATTRIBUTION_MISMATCH_CODE =
  "revert_undo_attribution_mismatch";

/**
 * Outcome of one bound undo attempt. `ok: false` never means "nothing
 * to worry about": `applied` marks an undo that ran but did not land
 * attributed to the binding (detached custody / attribution
 * mismatch), which forbids repeating the operation.
 */
export type UndoRevertOutcome =
  | {
      ok: true;
      revision: string | null;
      log: UndoRedoLogState | null;
    }
  | {
      ok: false;
      code: string;
      error: string;
      applied: boolean;
    };

export interface OverrideRevertUndoDeps {
  readLogState: () => Promise<{ size: number; cursor: number }>;
  readRevision: () => Promise<string | null>;
  undoScene: () => Promise<UndoRedoResult>;
}

interface HistoryRead {
  revision: string | null;
  logSize: number;
  logCursor: number;
}

async function readHistoryOnce(
  deps: OverrideRevertUndoDeps,
): Promise<HistoryRead> {
  const revision = await deps.readRevision();
  const log = await deps.readLogState();
  return { revision, logSize: log.size, logCursor: log.cursor };
}

/**
 * Bracketed history read: two consecutive reads must agree, or the
 * history moved while being observed and no binding may be taken
 * from the torn pair. Returns `null` on drift or read failure.
 */
async function readHistoryBracketed(
  deps: OverrideRevertUndoDeps,
): Promise<HistoryRead | null> {
  try {
    const first = await readHistoryOnce(deps);
    const second = await readHistoryOnce(deps);
    if (
      first.revision !== null &&
      second.revision !== null &&
      first.revision !== second.revision
    ) {
      return null;
    }
    if (
      first.logSize !== second.logSize ||
      first.logCursor !== second.logCursor
    ) {
      return null;
    }
    return {
      revision: second.revision ?? first.revision,
      logSize: second.logSize,
      logCursor: second.logCursor,
    };
  } catch {
    return null;
  }
}

/**
 * Capture the history identity of a revert that has just landed.
 * `null` means the identity could not be established (binding reads
 * unavailable or history moving during capture); the caller keeps
 * the revert banner but its Undo will refuse instead of guessing.
 */
export async function captureRevertBinding(
  deps: OverrideRevertUndoDeps = defaultOverrideRevertUndoDeps(),
): Promise<RevertHistoryBinding | null> {
  return readHistoryBracketed(deps);
}

function fail(code: string, error: string, applied = false): UndoRevertOutcome {
  return { ok: false, code, error, applied };
}

/**
 * Undo exactly the bound revert. See the module doc: missing binding
 * and interleaved history are explicit refusals that never invoke
 * undo; success requires the attributed gateway result to land one
 * log step back from the bound cursor when the lane reports a log.
 */
export async function undoBoundRevert(
  binding: RevertHistoryBinding | null,
  deps: OverrideRevertUndoDeps = defaultOverrideRevertUndoDeps(),
): Promise<UndoRevertOutcome> {
  if (binding === null) {
    return fail(
      REVERT_BINDING_MISSING_CODE,
      "no history binding was captured for this revert; undoing it is not available",
    );
  }
  const current = await readHistoryBracketed(deps);
  if (current === null) {
    // Distinguish "history is moving" from "reads unavailable" only
    // by retrying the raw reads once: a throw means unavailable,
    // a successful-but-torn bracket means conflict.
    let readable = true;
    try {
      await readHistoryOnce(deps);
    } catch {
      readable = false;
    }
    return readable
      ? fail(
          REVERT_BINDING_CONFLICT_CODE,
          "scene history changed while the revert binding was being checked; another operation was interleaved",
        )
      : fail(
          REVERT_BINDING_UNAVAILABLE_CODE,
          "scene history state is unavailable; the revert binding cannot be verified",
        );
  }
  if (
    binding.revision !== null &&
    current.revision !== null &&
    binding.revision !== current.revision
  ) {
    return fail(
      REVERT_BINDING_CONFLICT_CODE,
      "scene revision changed since the revert; another operation was interleaved and will not be undone by this revert's Undo",
    );
  }
  if (
    current.logSize !== binding.logSize ||
    current.logCursor !== binding.logCursor
  ) {
    return fail(
      REVERT_BINDING_CONFLICT_CODE,
      "operation log moved since the revert; another operation was interleaved and will not be undone by this revert's Undo",
    );
  }

  let result: UndoRedoResult;
  try {
    result = await deps.undoScene();
  } catch (e) {
    return fail(
      REVERT_BINDING_UNAVAILABLE_CODE,
      e instanceof Error ? e.message : String(e),
    );
  }
  if (!result.ok) {
    return fail(result.code, result.error, result.applied);
  }
  if (result.log !== null) {
    const oneStepBack =
      result.log.cursor === binding.logCursor - 1 &&
      result.log.size === binding.logSize;
    const revisionMoved =
      binding.revision !== null &&
      result.revision !== null &&
      result.revision === binding.revision;
    if (!oneStepBack || revisionMoved) {
      return fail(
        REVERT_UNDO_ATTRIBUTION_MISMATCH_CODE,
        "undo ran but its attributed log is not one step back from the revert binding; the revert restore is not credited",
        true,
      );
    }
  }
  return { ok: true, revision: result.revision, log: result.log };
}

/**
 * Real deps over the gateway singleton: revision and the attributed
 * undo come from `EditorGateway` (TASK-509 lane); the log position
 * reads the bridge `get_log_state` export the gateway types. An
 * absent bridge/export throws here and surfaces as
 * `revert_binding_unavailable` — never a fabricated position.
 */
export function defaultOverrideRevertUndoDeps(): OverrideRevertUndoDeps {
  return {
    readRevision: () => getEditorGateway().getSceneRevision(),
    readLogState: async () => {
      const gateway = getEditorGateway();
      await gateway.whenReady();
      const read = gateway.bridge?.get_log_state;
      if (typeof read !== "function") {
        throw new Error("get_log_state export not available");
      }
      const raw = await read();
      const parsed: unknown =
        typeof raw === "string" ? (JSON.parse(raw) as unknown) : raw;
      if (
        parsed === null ||
        typeof parsed !== "object" ||
        Array.isArray(parsed)
      ) {
        throw new Error("get_log_state returned a malformed result");
      }
      const record = parsed as Record<string, unknown>;
      const size = record.size;
      const cursor = record.cursor;
      if (
        typeof size !== "number" ||
        !Number.isInteger(size) ||
        typeof cursor !== "number" ||
        !Number.isInteger(cursor)
      ) {
        throw new Error("get_log_state returned a malformed log position");
      }
      return { size, cursor };
    },
    undoScene: () => getEditorGateway().undoScene(),
  };
}
