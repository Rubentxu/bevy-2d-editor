/**
 * Headless node proof for the bound override-revert undo lane
 * (TASK-699, R26 b08). Bundled and run by the shared TASK-403 Node
 * runner (`node tools/pipeline-inventory/node-proofs.mjs`).
 *
 * What is real: `captureRevertBinding` / `undoBoundRevert` decision
 * logic over injected deps with the gateway's `UndoRedoResult`
 * shapes. What is simulated: the revision/log reads and the
 * attributed undo itself (in-memory fakes with Rust-like values).
 *
 * Runtime contract asserted here:
 * - a missing binding refuses with `revert_binding_missing` and
 *   never invokes undo (no silent success, banner-safe);
 * - a torn capture (history moving between bracket reads) yields
 *   no binding at all;
 * - an interleaved operation (revision or log position drift)
 *   refuses with `revert_binding_conflict` and never invokes undo,
 *   so the interleaved operation is not consumed;
 * - unavailable history reads refuse with
 *   `revert_binding_unavailable` and never invoke undo;
 * - the attributed undo is credited only when its log lands
 *   exactly one step back from the bound cursor (mismatch stays a
 *   failure with `applied: true`); the legacy lane (revision/log
 *   explicitly unknown) is credited on the pre-flight binding
 *   check alone;
 * - a typed gateway failure (e.g. `export_not_available` when no
 *   undo binding exists) propagates verbatim, unapplied.
 */

import {
  captureRevertBinding,
  undoBoundRevert,
  REVERT_BINDING_CONFLICT_CODE,
  REVERT_BINDING_MISSING_CODE,
  REVERT_BINDING_UNAVAILABLE_CODE,
  REVERT_UNDO_ATTRIBUTION_MISMATCH_CODE,
  type OverrideRevertUndoDeps,
  type RevertHistoryBinding,
} from "./override-revert-undo";
import {
  EXPORT_NOT_AVAILABLE_CODE,
  type UndoRedoResult,
} from "./EditorGateway";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  if (!Object.is(actual, expected)) {
    throw new Error(
      `assertion failed: ${label} (expected ${String(expected)}, got ${String(actual)})`,
    );
  }
  console.log(`ok ${assertions} - ${label}`);
}

// ── fake deps ───────────────────────────────────────────────────────────

interface FakeState {
  revision: string | null;
  logSize: number;
  logCursor: number;
  revisions?: string[];
  undoResult: UndoRedoResult;
  undoCalls: number;
  failLogReads?: boolean;
}

function fakeDeps(state: FakeState): OverrideRevertUndoDeps {
  return {
    readRevision: async () => {
      if (state.revisions && state.revisions.length > 0) {
        return state.revisions.shift() ?? state.revision;
      }
      return state.revision;
    },
    readLogState: async () => {
      if (state.failLogReads) throw new Error("get_log_state unavailable");
      return { size: state.logSize, cursor: state.logCursor };
    },
    undoScene: async () => {
      state.undoCalls += 1;
      return state.undoResult;
    },
  };
}

const BOUND: RevertHistoryBinding = {
  revision: "3:scene-a",
  logSize: 4,
  logCursor: 3,
};

function attributedOk(
  overrides: {
    revision?: string;
    cursor?: number;
    size?: number;
  } = {},
): UndoRedoResult {
  return {
    ok: true,
    op: "undo",
    snapshot: { scene_id: "scene-a" },
    revision: overrides.revision ?? "2:scene-a",
    log: {
      size: overrides.size ?? 4,
      cursor: overrides.cursor ?? 2,
      can_undo: true,
      can_redo: true,
      dirty: true,
    },
  };
}

async function main(): Promise<void> {
  // Capture: stable history binds revision + log position.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const binding = await captureRevertBinding(fakeDeps(state));
    check(binding !== null, "capture binds on stable history");
    eq(binding?.revision, "3:scene-a", "capture records the revision");
    eq(binding?.logCursor, 3, "capture records the top (revert) cursor");
    eq(binding?.logSize, 4, "capture records the log size");
  }

  // Capture: history moving between bracket reads yields no binding.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      revisions: ["3:scene-a", "4:scene-a", "4:scene-a", "4:scene-a"],
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const binding = await captureRevertBinding(fakeDeps(state));
    eq(binding, null, "capture refuses a torn bracket (no binding)");
  }

  // Missing binding: refuse, never invoke undo, never fake success.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(null, fakeDeps(state));
    check(!outcome.ok, "missing binding is a failure outcome");
    if (!outcome.ok) {
      eq(outcome.code, REVERT_BINDING_MISSING_CODE, "missing binding code");
      eq(outcome.applied, false, "missing binding applied nothing");
    }
    eq(state.undoCalls, 0, "missing binding never invokes undo");
  }

  // Interleaved revision: refuse without consuming the foreign op.
  {
    const state: FakeState = {
      revision: "4:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(!outcome.ok, "interleaved revision is a failure outcome");
    if (!outcome.ok) {
      eq(outcome.code, REVERT_BINDING_CONFLICT_CODE, "revision drift code");
    }
    eq(state.undoCalls, 0, "revision drift never invokes undo");
  }

  // Interleaved log position (undo/redo/other op moved the cursor).
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 5,
      logCursor: 4,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(!outcome.ok, "interleaved log position is a failure outcome");
    if (!outcome.ok) {
      eq(outcome.code, REVERT_BINDING_CONFLICT_CODE, "log drift code");
    }
    eq(state.undoCalls, 0, "log drift never invokes undo");
  }

  // Unavailable history reads: refuse as unavailable, never undo.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
      failLogReads: true,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(!outcome.ok, "unavailable reads are a failure outcome");
    if (!outcome.ok) {
      eq(
        outcome.code,
        REVERT_BINDING_UNAVAILABLE_CODE,
        "unavailable reads code",
      );
    }
    eq(state.undoCalls, 0, "unavailable reads never invoke undo");
  }

  // Happy path: bound history intact, attributed undo lands one
  // step back from the bound cursor.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk(),
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(outcome.ok, "intact binding + attributed undo succeeds");
    if (outcome.ok) {
      eq(outcome.revision, "2:scene-a", "success carries the undo revision");
      eq(outcome.log?.cursor, 2, "success log is one step back");
    }
    eq(state.undoCalls, 1, "happy path invokes undo exactly once");
  }

  // Binding absent in the bridge: the gateway's typed
  // export_not_available failure propagates unapplied (the old
  // raw `getBridgeFn("undo")?.()` silently succeeded here).
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: {
        ok: false,
        op: "undo",
        error: "undo export not available",
        code: EXPORT_NOT_AVAILABLE_CODE,
        applied: false,
      },
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(!outcome.ok, "export-unavailable undo is a failure outcome");
    if (!outcome.ok) {
      eq(outcome.code, EXPORT_NOT_AVAILABLE_CODE, "gateway code propagates");
      eq(outcome.applied, false, "export-unavailable applied nothing");
    }
    eq(state.undoCalls, 1, "bound check passed, gateway refused the lane");
  }

  // Attribution mismatch: undo ran but its log is not one step back
  // from the binding — do not credit the revert restore.
  {
    const state: FakeState = {
      revision: "3:scene-a",
      logSize: 4,
      logCursor: 3,
      undoResult: attributedOk({ cursor: 3 }),
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(BOUND, fakeDeps(state));
    check(!outcome.ok, "attribution mismatch is a failure outcome");
    if (!outcome.ok) {
      eq(
        outcome.code,
        REVERT_UNDO_ATTRIBUTION_MISMATCH_CODE,
        "attribution mismatch code",
      );
      eq(outcome.applied, true, "mismatch marks the undo as applied");
    }
  }

  // Legacy lane: revision binding absent at capture and undo time;
  // log identity alone binds, gateway reports revision/log unknown.
  {
    const legacyBinding: RevertHistoryBinding = {
      revision: null,
      logSize: 2,
      logCursor: 1,
    };
    const state: FakeState = {
      revision: null,
      logSize: 2,
      logCursor: 1,
      undoResult: {
        ok: true,
        op: "undo",
        snapshot: { scene_id: "scene-a" },
        revision: null,
        log: null,
      },
      undoCalls: 0,
    };
    const outcome = await undoBoundRevert(legacyBinding, fakeDeps(state));
    check(outcome.ok, "legacy lane succeeds on log identity alone");
    eq(state.undoCalls, 1, "legacy lane invokes undo once");
  }

  console.log(
    `OVERRIDE-REVERT-UNDO NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
