/**
 * useChangeWorkbench — state manager for the ChangeWorkbench panel.
 *
 * Manages:
 * - The list of pending ChangeSets awaiting approval
 * - Per-ChangeSet selection state (which op indices are selected)
 * - The queue of ChangeSets being reviewed
 * - Recent ChangeSet history summaries
 *
 * Exposes actions: approve, approveSelected, reject.
 *
 * This hook is NOT responsible for rendering — it only manages state and
 * delegates I/O to EditorGateway.
 */

import { useCallback, useReducer, type Reducer } from "react";
import {
  getEditorGateway,
  type PendingChangeSetSummary,
  type ChangeSetSummary,
  type ApproveSelectedOpsResult,
  type ChangeSetDiff,
  type ChangeSetPreviewReceipt,
} from "../services/EditorGateway";
import { confirmAppliedEffect } from "../services/changeset-verification";

// ─── Types ────────────────────────────────────────────────────────────────────

export interface PendingChangeSet extends PendingChangeSetSummary {
  /** Indices of ops currently selected for approval. */
  selectedIndices: Set<number>;
  /** Expanded/collapsed state of the card. */
  expanded: boolean;
}

export interface ChangeSetQueueState {
  /** All pending ChangeSets retrieved from the WASM registry. */
  pending: PendingChangeSet[];
  /** ChangeSets that were recently approved/rejected (for the history panel). */
  history: ChangeSetSummary[];
  /** Whether the pending list is currently being loaded. */
  loading: boolean;
  /** Error message if the last fetch failed. */
  error: string | null;
  /** ID of the ChangeSet currently being reviewed (or null). */
  activeId: string | null;
  /** TASK-786 AC2: receipt of the last approval attempt, contrasted
   * with an independent post-apply read. Survives background polls
   * (it describes a finished operation, not pending state). */
  lastVerification: ApplyVerification | null;
}

/** TASK-786 AC2 approval receipt: capability route, revisions,
 * bridge-call cost, and whether an independent read confirmed the
 * previewed effect. `confirmed: false` after a successful apply
 * means the effect was NOT observed — never a success claim. */
export interface ApplyVerification {
  changeId: string;
  /** Authorized capability route that performed the apply. */
  capability: string;
  /** Revision the proposal was previewed/validated against. */
  baseRevision: string | null;
  /** Revision from the independent post-apply observation. */
  confirmedRevision: string | null;
  /** Gateway lane invocations spent (preview + apply + read). */
  calls: number;
  confirmed: boolean;
  detail: string;
  /** Typed refusal code when the apply itself was refused. */
  errorCode: string | null;
}

function diffIsEmpty(diff: ChangeSetDiff): boolean {
  return (
    diff.added_entities.length === 0 &&
    diff.removed_entities.length === 0 &&
    diff.modified_entities.length === 0 &&
    diff.added_instances.length === 0 &&
    diff.removed_instances.length === 0 &&
    diff.modified_instances.length === 0 &&
    (diff.component_diffs ?? []).length === 0
  );
}

// ─── Actions ─────────────────────────────────────────────────────────────────

type Action =
  | { type: "SET_PENDING"; pending: PendingChangeSet[] }
  | { type: "SET_PENDING_PRESERVE_ERROR"; pending: PendingChangeSet[] }
  | { type: "SET_HISTORY"; history: ChangeSetSummary[] }
  | { type: "SET_LOADING"; loading: boolean }
  | { type: "SET_ERROR"; error: string | null }
  | { type: "SET_ACTIVE"; id: string | null }
  | { type: "TOGGLE_OP"; id: string; index: number }
  | { type: "SELECT_ALL"; id: string }
  | { type: "DESELECT_ALL"; id: string }
  | { type: "REMOVE_PENDING"; id: string }
  | { type: "SET_VERIFICATION"; verification: ApplyVerification };

function reducer(
  state: ChangeSetQueueState,
  action: Action,
): ChangeSetQueueState {
  switch (action.type) {
    case "SET_PENDING":
      return { ...state, pending: action.pending, loading: false, error: null };

    case "SET_PENDING_PRESERVE_ERROR":
      // Refresh after a failed approval: show the restored pending tail
      // without clearing the error the caller is about to dispatch.
      return { ...state, pending: action.pending, loading: false };

    case "SET_HISTORY":
      return { ...state, history: action.history };

    case "SET_LOADING":
      return { ...state, loading: action.loading };

    case "SET_ERROR":
      return { ...state, error: action.error, loading: false };

    case "SET_ACTIVE": {
      const pending = state.pending.map((cs) => ({
        ...cs,
        expanded: cs.id === action.id ? true : cs.expanded,
      }));
      return { ...state, activeId: action.id, pending };
    }

    case "TOGGLE_OP": {
      const pending = state.pending.map((cs) => {
        if (cs.id !== action.id) return cs;
        const selectedIndices = new Set(cs.selectedIndices);
        if (selectedIndices.has(action.index)) {
          selectedIndices.delete(action.index);
        } else {
          selectedIndices.add(action.index);
        }
        return { ...cs, selectedIndices };
      });
      return { ...state, pending };
    }

    case "SELECT_ALL": {
      const pending = state.pending.map((cs) => {
        if (cs.id !== action.id) return cs;
        return {
          ...cs,
          selectedIndices: new Set(
            Array.from({ length: cs.op_count }, (_, i) => i),
          ),
        };
      });
      return { ...state, pending };
    }

    case "DESELECT_ALL": {
      const pending = state.pending.map((cs) => {
        if (cs.id !== action.id) return cs;
        return { ...cs, selectedIndices: new Set<number>() };
      });
      return { ...state, pending };
    }

    case "REMOVE_PENDING":
      return {
        ...state,
        pending: state.pending.filter((cs) => cs.id !== action.id),
        activeId: state.activeId === action.id ? null : state.activeId,
      };

    case "SET_VERIFICATION":
      return { ...state, lastVerification: action.verification };

    default:
      return state;
  }
}

const initialState: ChangeSetQueueState = {
  pending: [],
  history: [],
  loading: false,
  error: null,
  activeId: null,
  lastVerification: null,
};

// ─── Hook ─────────────────────────────────────────────────────────────────────

export function useChangeWorkbench() {
  const [state, dispatch] = useReducer(reducer, initialState);

  /** Refresh the pending ChangeSets from the WASM registry. */
  const refreshPending = useCallback(async (preserveError = false) => {
    dispatch({ type: "SET_LOADING", loading: true });
    const gateway = getEditorGateway();
    const result = await gateway.getPendingChangeSets();
    if (!result.ok) {
      dispatch({ type: "SET_ERROR", error: result.error ?? "Unknown error" });
      return;
    }
    const pending: PendingChangeSet[] = (result.value ?? []).map((cs) => ({
      ...cs,
      selectedIndices: new Set<number>(),
      expanded: false,
    }));
    dispatch(
      preserveError
        ? { type: "SET_PENDING_PRESERVE_ERROR", pending }
        : { type: "SET_PENDING", pending },
    );
  }, []);

  /** Refresh recent history from the operation log. */
  const refreshHistory = useCallback(async () => {
    const gateway = getEditorGateway();
    const result = await gateway.getChangeSetSummaries();
    if (!result.ok) {
      // History errors are non-fatal — just log and keep current history.
      console.warn("[ChangeWorkbench] failed to load history:", result.error);
      return;
    }
    dispatch({ type: "SET_HISTORY", history: result.value ?? [] });
  }, []);

  /** Load both pending and history. `preserveError` keeps a visible
   * approval error across background polls: a plain refresh dispatches
   * SET_PENDING, which resets `error` to null. */
  const load = useCallback(
    async (preserveError = false) => {
      await Promise.all([refreshPending(preserveError), refreshHistory()]);
    },
    [refreshPending, refreshHistory],
  );

  /**
   * TASK-786 AC2: contrast a successful apply with a fresh coherent
   * observation. Full approvals spot-check every previewed field
   * (`confirmAppliedEffect`); subset approvals and preview-less
   * lanes (importer/gallery) confirm by revision advance only and
   * say so. An unavailable observation never confirms.
   */
  const observeAndConfirm = useCallback(
    async (
      id: string,
      preview: ChangeSetPreviewReceipt | null,
      beforeToken: string | null,
      calls: number,
      partial: boolean,
    ): Promise<ApplyVerification> => {
      const base = {
        changeId: id,
        capability: "change_set.apply",
        baseRevision: preview?.base_revision ?? null,
        errorCode: null,
      };
      const obs = await getEditorGateway().observeSceneSnapshot();
      if (obs.status !== "ok") {
        return {
          ...base,
          confirmedRevision: null,
          calls,
          confirmed: false,
          detail: `Applied, but the independent read was unavailable (observation: ${obs.status}); the effect is NOT confirmed. ${calls} bridge calls (preview, apply, read attempt).`,
        };
      }
      const revision = obs.revision;
      if (preview && diffIsEmpty(preview.diff)) {
        return {
          ...base,
          confirmedRevision: revision,
          calls,
          confirmed: true,
          detail: `Preview declared no changes and the independent read agrees (revision ${revision ?? "unknown"}); nothing to spot-check. ${calls} bridge calls (preview, apply, independent read).`,
        };
      }
      if (preview && !partial) {
        const c = confirmAppliedEffect(preview.diff, obs.snapshot);
        return {
          ...base,
          confirmedRevision: revision,
          calls,
          confirmed: c.confirmed,
          detail: c.confirmed
            ? `Confirmed by independent read: ${c.detail}. ${calls} bridge calls (preview, apply, independent read).`
            : `NOT confirmed by independent read: ${c.detail}. ${calls} bridge calls (preview, apply, independent read).`,
        };
      }
      // Counter-token lane (like-with-like): the observation token
      // is compared against the pre-apply token, never against the
      // preview's content hash.
      if (revision && beforeToken && revision !== beforeToken) {
        return {
          ...base,
          confirmedRevision: revision,
          calls,
          confirmed: true,
          detail: `Independent read revision advanced ${beforeToken} → ${revision}${partial ? "; subset approval — per-field spot-check skipped for partial applies" : "; preview unavailable for spot-check"} (${calls} bridge calls).`,
        };
      }
      return {
        ...base,
        confirmedRevision: revision,
        calls,
        confirmed: false,
        detail: `Applied, but the independent read does not show a revision advance past ${beforeToken ?? "an unknown base token"}; the effect is NOT confirmed (${calls} bridge calls).`,
      };
    },
    [],
  );

  /** Shared refusal bookkeeping (TASK-786): receipt + restored book. */
  const recordRefusal = useCallback(
    async (
      id: string,
      error: string | null,
      code: string | null,
      preview: ChangeSetPreviewReceipt | null,
    ) => {
      dispatch({
        type: "SET_VERIFICATION",
        verification: {
          changeId: id,
          capability: "change_set.apply",
          baseRevision: preview?.base_revision ?? null,
          confirmedRevision: null,
          calls: 3,
          confirmed: false,
          detail: `Apply refused: ${error ?? "Approve failed"} — recoverable error: the proposal stays pending for re-review (3 bridge calls: preview, revision read, apply).`,
          errorCode: code,
        },
      });
      await refreshPending(true);
      dispatch({ type: "SET_ERROR", error: error ?? "Approve failed" });
    },
    [refreshPending],
  );

  /** Approve all ops in a ChangeSet (preview → apply → independent read). */
  const approveChangeSet = useCallback(
    async (id: string) => {
      const gateway = getEditorGateway();
      const previewResult = await gateway.previewChangeSet(id);
      const preview = previewResult.ok ? previewResult.value : null;
      const beforeToken = await gateway.getSceneRevision();
      const result = await gateway.approveChangeSet(id);
      if (!result.ok) {
        // Explicit-partial: a mid-apply failure applied a prefix and
        // restored the tail as pending — refresh it instead of leaving
        // the stale card, then surface the cause.
        await recordRefusal(
          id,
          result.error ?? null,
          result.code ?? null,
          preview,
        );
        return false;
      }
      const verification = await observeAndConfirm(
        id,
        preview,
        beforeToken,
        4,
        false,
      );
      dispatch({ type: "SET_VERIFICATION", verification });
      dispatch({ type: "REMOVE_PENDING", id });
      await refreshHistory();
      return true;
    },
    [observeAndConfirm, recordRefusal, refreshHistory],
  );

  /** Approve only the selected op indices in a ChangeSet. */
  const approveSelectedOps = useCallback(
    async (id: string, indices: number[]) => {
      if (indices.length === 0) return false;
      const gateway = getEditorGateway();
      const previewResult = await gateway.previewChangeSet(id);
      const preview = previewResult.ok ? previewResult.value : null;
      const beforeToken = await gateway.getSceneRevision();
      const result = await gateway.approveSelectedOps(id, indices);
      if (!result.ok) {
        await recordRefusal(
          id,
          result.error ?? null,
          result.code ?? null,
          preview,
        );
        return false;
      }
      const verification = await observeAndConfirm(
        id,
        preview,
        beforeToken,
        4,
        true,
      );
      dispatch({ type: "SET_VERIFICATION", verification });
      if (result.value?.remaining) {
        // Partial success: unselected ops stayed pending in WASM.
        // Refresh from the registry instead of consuming the card.
        await refreshPending();
      } else {
        dispatch({ type: "REMOVE_PENDING", id });
      }
      await refreshHistory();
      return true;
    },
    [observeAndConfirm, recordRefusal, refreshHistory, refreshPending],
  );

  /** Reject and discard a ChangeSet. */
  const rejectChangeSet = useCallback(async (id: string) => {
    const gateway = getEditorGateway();
    const result = await gateway.rejectChangeSet(id);
    if (!result.ok) {
      dispatch({ type: "SET_ERROR", error: result.error ?? "Reject failed" });
      return false;
    }
    dispatch({ type: "REMOVE_PENDING", id });
    return true;
  }, []);

  /** Toggle a single op selection in a ChangeSet. */
  const toggleOp = useCallback((id: string, index: number) => {
    dispatch({ type: "TOGGLE_OP", id, index });
  }, []);

  /** Select all ops in a ChangeSet. */
  const selectAll = useCallback((id: string) => {
    dispatch({ type: "SELECT_ALL", id });
  }, []);

  /** Deselect all ops in a ChangeSet. */
  const deselectAll = useCallback((id: string) => {
    dispatch({ type: "DESELECT_ALL", id });
  }, []);

  /** Set the actively-reviewed ChangeSet. */
  const setActive = useCallback((id: string | null) => {
    dispatch({ type: "SET_ACTIVE", id });
  }, []);

  return {
    state,
    load,
    refreshPending,
    refreshHistory,
    approveChangeSet,
    approveSelectedOps,
    rejectChangeSet,
    toggleOp,
    selectAll,
    deselectAll,
    setActive,
  };
}
