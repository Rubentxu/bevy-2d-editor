/**
 * ChangeWorkbenchPanel — ADR-0039 implementation.
 *
 * Two-section UI:
 * 1. **Pending** — ChangeSets awaiting approval (from the WASM registry).
 *    Each card shows ops with checkboxes, rationale, and Approve/Reject buttons.
 * 2. **History** — Recent ChangeSet summaries from the operation log.
 *
 * The panel is rendered as an internal tab in BottomDock.
 */

import { useCallback, useEffect, useState } from "react";
import type { useChangeWorkbench } from "../hooks/useChangeWorkbench";
import type { PendingChangeSet } from "../hooks/useChangeWorkbench";
import {
  getEditorGateway,
  type ChangeSetPreviewReceipt,
  type ChangeSetSummary,
} from "../services/EditorGateway";
import { callBridge } from "../services/bridge-call";
import ChangeSetDiffView from "./ChangeSetDiffView";

// TASK-84 AC2: derive a human label from the real op payload returned
// by `get_pending_change_set_ops` (serde_json::Value per op). Prefers
// the op type plus its salient target; falls back to a truncated JSON
// rendering when an op carries neither.
function formatOpLabel(op: unknown, index: number): string {
  if (op === null || typeof op !== "object") return `Op ${index + 1}`;
  const o = op as Record<string, unknown>;
  const type = String(
    o.type ?? o.kind ?? o.cmd ?? o.command ?? o.op ?? "",
  ).trim();
  const text = (v: unknown): string => {
    if (v === null || v === undefined) return "";
    if (Array.isArray(v)) return v.map(String).join(".");
    return String(v);
  };
  // Importer ops carry `local_id` (asset surface) instead of `entity_id`;
  // their LevelDocument payload names the destination logical path.
  const values = (o.values ?? {}) as Record<string, unknown>;
  const target =
    text(o.entity_id) ||
    text(o.local_id) ||
    text(o.id) ||
    text(values.logical_path);
  const name = text(o.name) || text(o.new_name);
  const fieldType = text(o.type_id);
  const fieldPath = text(o.field_path);
  const parts: string[] = [];
  if (target) parts.push(target);
  if (name && name !== target) parts.push(`(${name})`);
  if (fieldType) parts.push(fieldType);
  if (fieldPath) parts.push(fieldPath);
  const head = type || `Op ${index + 1}`;
  if (parts.length > 0) return `${head} ${parts.join(" ")}`.trim();
  if (type) return type;
  const json = JSON.stringify(o);
  return json.length > 80 ? `${json.slice(0, 77)}…` : json;
}

/** Parse a `get_pending_change_set_ops` payload (array or JSON string). */
function parseOpsPayload(raw: unknown): unknown[] {
  const parsed: unknown =
    typeof raw === "string" ? (raw ? JSON.parse(raw) : []) : raw;
  if (!Array.isArray(parsed)) {
    throw new Error("unexpected operations payload");
  }
  return parsed;
}

// ─── Sub-components ────────────────────────────────────────────────────────────

interface OpRowProps {
  index: number;
  label: string;
  selected: boolean;
  onToggle: () => void;
}

function OpRow({ index, label, selected, onToggle }: OpRowProps) {
  return (
    <label className="cw-op-row">
      <input
        type="checkbox"
        checked={selected}
        onChange={onToggle}
        aria-label={`Op ${index + 1}: ${label}`}
      />
      <span className="cw-op-index">{index + 1}</span>
      <span className="cw-op-label">{label}</span>
    </label>
  );
}

interface PendingCardProps {
  cs: PendingChangeSet;
  onToggleOp: (index: number) => void;
  onSelectAll: () => void;
  onDeselectAll: () => void;
  onApproveSelected: () => void;
  onApproveAll: () => void;
  onReject: () => void;
  isActive: boolean;
  onSetActive: () => void;
  /** TASK-786 AC1: jump from a previewed diff to the affected entity. */
  onJumpToEntity?: (entityId: string) => void;
}

function PendingCard({
  cs,
  onToggleOp,
  onSelectAll,
  onDeselectAll,
  onApproveSelected,
  onApproveAll,
  onReject,
  isActive,
  onSetActive,
  onJumpToEntity,
}: PendingCardProps) {
  const selectedCount = cs.selectedIndices.size;
  const allSelected = selectedCount === cs.op_count && cs.op_count > 0;

  // Auto-expand the active card.
  const [expanded, setExpanded] = useState(isActive);
  useEffect(() => {
    if (isActive) setExpanded(true);
  }, [isActive]);

  // TASK-84 AC2 + TASK-345: load the real op labels when the card
  // expands so approval never acts on ops the user has not seen. Until
  // a load succeeds (`opsReady`) the card renders no op rows and every
  // apply action — Approve all, Apply selected, Select all — stays
  // disabled; a failed load shows the error with a retry that reloads
  // the ops. Reject needs no loaded ops (it discards, never applies).
  const [opLabels, setOpLabels] = useState<string[] | null>(null);
  const [opsLoading, setOpsLoading] = useState(false);
  const [opsError, setOpsError] = useState<string | null>(null);
  const [opsRetryNonce, setOpsRetryNonce] = useState(0);
  const opsReady = opLabels !== null && !opsError;
  const retryOpsLoad = () => {
    setOpLabels(null);
    setOpsError(null);
    setOpsRetryNonce((n) => n + 1);
  };
  useEffect(() => {
    if (!expanded || opLabels !== null || opsLoading) return;
    let cancelled = false;
    setOpsLoading(true);
    setOpsError(null);
    void (async () => {
      try {
        const raw = await callBridge("get_pending_change_set_ops", cs.id);
        const ops = parseOpsPayload(raw);
        if (ops.length !== cs.op_count) {
          throw new Error(
            `expected ${cs.op_count} operations, got ${ops.length}`,
          );
        }
        if (!cancelled) {
          setOpLabels(ops.map((op, i) => formatOpLabel(op, i)));
        }
      } catch (e) {
        if (!cancelled) {
          setOpsError(e instanceof Error ? e.message : String(e));
        }
      } finally {
        if (!cancelled) setOpsLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
    // Re-run on collapse/expand and on the error state's retry button
    // (opsRetryNonce); cs.id is stable across 5s polls.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [expanded, cs.id, opsRetryNonce]);

  // TASK-786 AC1/AC2: discardable preview over a clone (per-component
  // diffs + declared scope). Independent of the ops gate above: the
  // approval lane re-previews internally before applying; this button
  // is the review surface. A typed failure (expired proposal,
  // importer lane) shows its cause instead of an empty diff.
  const [preview, setPreview] = useState<ChangeSetPreviewReceipt | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const loadPreview = useCallback(async () => {
    setPreviewLoading(true);
    setPreviewError(null);
    const result = await getEditorGateway().previewChangeSet(cs.id);
    setPreviewLoading(false);
    if (result.ok) {
      setPreview(result.value);
    } else {
      setPreviewError(result.error ?? "Preview failed");
    }
  }, [cs.id]);

  return (
    <article
      className={`cw-card${isActive ? " cw-card--active" : ""}`}
      data-change-set-id={cs.id}
      aria-label={`Pending proposal from ${cs.actor}`}
    >
      <header
        className="cw-card-header"
        onClick={() => {
          setExpanded((v) => !v);
          if (!isActive) onSetActive();
        }}
        role="button"
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            setExpanded((v) => !v);
            if (!isActive) onSetActive();
          }
        }}
        aria-expanded={expanded}
      >
        <div className="cw-card-meta">
          <span className="cw-badge">{cs.origin}</span>
          <span className="cw-actor">{cs.actor}</span>
          <span className="cw-op-count">
            {cs.op_count} op{cs.op_count !== 1 ? "s" : ""}
          </span>
        </div>
        <div className="cw-card-actions">
          <button
            type="button"
            className="cw-btn cw-btn--reject"
            onClick={(e) => {
              e.stopPropagation();
              onReject();
            }}
            aria-label="Reject proposal"
            title="Reject all"
          >
            ✕
          </button>
          <button
            type="button"
            className="cw-btn cw-btn--expand"
            aria-label={expanded ? "Collapse" : "Expand"}
          >
            {expanded ? "▴" : "▾"}
          </button>
        </div>
      </header>

      {cs.rationale && <p className="cw-rationale">{cs.rationale}</p>}

      {expanded && (
        <div className="cw-card-body">
          {opsLoading && opLabels === null && (
            <p className="cw-empty" data-testid={`cw-ops-loading-${cs.id}`}>
              Loading operations…
            </p>
          )}
          {opsError && (
            <div
              className="cw-empty cw-error"
              role="alert"
              data-testid={`cw-ops-error-${cs.id}`}
            >
              <p>Could not load operations: {opsError}</p>
              <button
                type="button"
                className="cw-btn cw-btn--secondary"
                data-testid={`cw-ops-retry-${cs.id}`}
                onClick={retryOpsLoad}
              >
                Retry loading operations
              </button>
            </div>
          )}
          {opLabels !== null && (
            <div className="cw-op-list" role="list">
              {opLabels.map((label, i) => (
                <OpRow
                  key={i}
                  index={i}
                  label={label}
                  selected={cs.selectedIndices.has(i)}
                  onToggle={() => onToggleOp(i)}
                />
              ))}
            </div>
          )}

          <div className="cw-preview-row">
            <button
              type="button"
              className="cw-btn cw-btn--text"
              data-testid={`cw-preview-${cs.id}`}
              disabled={previewLoading}
              onClick={() => void loadPreview()}
            >
              {previewLoading ? "Previewing…" : "Preview changes"}
            </button>
            <span className="cw-selection-count">
              Discardable preview over a clone — nothing is written yet.
            </span>
          </div>
          {previewError && (
            <p
              className="cw-empty cw-error"
              role="alert"
              data-testid={`cw-preview-error-${cs.id}`}
            >
              Could not preview: {previewError}
            </p>
          )}
          {preview && (
            <ChangeSetDiffView
              diff={preview.diff}
              scope={preview.scope}
              capability={preview.capability}
              onJumpToEntity={onJumpToEntity}
              testIdPrefix={`cw-${cs.id}`}
            />
          )}

          <div className="cw-card-footer">
            <div className="cw-selection-controls">
              <button
                type="button"
                className="cw-btn cw-btn--text"
                disabled={!opsReady}
                onClick={allSelected ? onDeselectAll : onSelectAll}
              >
                {allSelected ? "Deselect all" : "Select all"}
              </button>
              <span className="cw-selection-count">
                {selectedCount} / {cs.op_count} selected
              </span>
            </div>
            <div className="cw-action-buttons">
              <button
                type="button"
                className="cw-btn cw-btn--secondary"
                disabled={!opsReady || selectedCount === 0}
                onClick={onApproveSelected}
                title={
                  opsReady ? "Apply only selected ops" : "Operations not loaded"
                }
              >
                Apply selected ({selectedCount})
              </button>
              <button
                type="button"
                className="cw-btn cw-btn--primary"
                disabled={!opsReady}
                onClick={onApproveAll}
                title={opsReady ? "Apply all ops" : "Operations not loaded"}
              >
                Approve all
              </button>
            </div>
          </div>
        </div>
      )}
    </article>
  );
}

interface HistoryItemProps {
  entry: ChangeSetSummary;
}

function HistoryItem({ entry }: HistoryItemProps) {
  const date = new Date(entry.applied_at_ms);
  const timeStr = date.toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
  const dateStr = date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });

  return (
    <li className="cw-history-item">
      <span className="cw-badge cw-badge--history">{entry.origin}</span>
      <span className="cw-actor">{entry.actor}</span>
      <span className="cw-history-time" title={date.toISOString()}>
        {dateStr} {timeStr}
      </span>
      <span className="cw-history-ops">
        {entry.ops_touched} op{entry.ops_touched !== 1 ? "s" : ""}
      </span>
    </li>
  );
}

// ─── Main Panel ─────────────────────────────────────────────────────────────

/**
 * TASK-341: the workbench state is owned by BottomDock (one
 * `useChangeWorkbench` instance): the dock polls it for the Workbench
 * badge and passes that same instance here, so the badge count is the
 * pending list this panel renders — a single truth. BottomDock also
 * owns the initial load and the 5s poll (preserving a visible approval
 * error across polls via `load(true)`).
 */
export type ChangeWorkbench = ReturnType<typeof useChangeWorkbench>;

export default function ChangeWorkbenchPanel({
  workbench,
  onJumpToEntity,
}: {
  workbench: ChangeWorkbench;
  /** TASK-786 AC1: jump from a previewed diff to the affected entity. */
  onJumpToEntity?: (entityId: string) => void;
}) {
  const {
    state,
    approveChangeSet,
    approveSelectedOps,
    rejectChangeSet,
    toggleOp,
    selectAll,
    deselectAll,
    setActive,
  } = workbench;

  const [activeTab, setActiveTab] = useState<"pending" | "history">("pending");

  const pendingEmpty = state.pending.length === 0;
  const historyEmpty = state.history.length === 0;

  return (
    <section className="cw-panel" data-testid="change-workbench">
      <div className="cw-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "pending"}
          className={`cw-tab${activeTab === "pending" ? " cw-tab--active" : ""}`}
          onClick={() => setActiveTab("pending")}
        >
          Pending proposals
          {state.pending.length > 0 && (
            <span className="cw-tab-badge">{state.pending.length}</span>
          )}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "history"}
          className={`cw-tab${activeTab === "history" ? " cw-tab--active" : ""}`}
          onClick={() => setActiveTab("history")}
        >
          History
        </button>
      </div>

      <div className="cw-content" role="tabpanel">
        {activeTab === "pending" && (
          <>
            {state.loading && pendingEmpty && (
              <p className="cw-empty">Loading pending proposals…</p>
            )}
            {state.error && <p className="cw-empty cw-error">{state.error}</p>}
            {state.lastVerification && (
              <div
                className="cw-verify-receipt"
                role="status"
                data-testid="cw-verify-receipt"
              >
                <strong>
                  {state.lastVerification.confirmed
                    ? "Confirmed by independent read"
                    : "Not confirmed by independent read"}
                </strong>
                <span>
                  {" "}
                  · route <code>
                    {state.lastVerification.capability}
                  </code> · {state.lastVerification.calls} bridge calls · base{" "}
                  {state.lastVerification.baseRevision ?? "unknown"} → read{" "}
                  {state.lastVerification.confirmedRevision ?? "unknown"}
                </span>
                <p data-testid="cw-verify-detail">
                  {state.lastVerification.detail}
                </p>
              </div>
            )}
            {pendingEmpty && !state.loading && (
              <p className="cw-empty">
                No pending proposals. Changes from agents will appear here for
                review.
              </p>
            )}
            {state.pending.length > 0 && (
              <div className="cw-pending-list">
                {state.pending.map((cs) => (
                  <PendingCard
                    key={cs.id}
                    cs={cs}
                    onToggleOp={(i) => toggleOp(cs.id, i)}
                    onSelectAll={() => selectAll(cs.id)}
                    onDeselectAll={() => deselectAll(cs.id)}
                    onApproveSelected={() =>
                      void approveSelectedOps(
                        cs.id,
                        Array.from(cs.selectedIndices),
                      )
                    }
                    onApproveAll={() => void approveChangeSet(cs.id)}
                    onReject={() => void rejectChangeSet(cs.id)}
                    isActive={state.activeId === cs.id}
                    onSetActive={() => setActive(cs.id)}
                    onJumpToEntity={onJumpToEntity}
                  />
                ))}
              </div>
            )}
          </>
        )}

        {activeTab === "history" && (
          <>
            {historyEmpty && (
              <p className="cw-empty">
                No recent proposals in the operation log.
              </p>
            )}
            {!historyEmpty && (
              <ul className="cw-history-list">
                {state.history.map((entry, i) => (
                  <HistoryItem key={`${entry.change_id}-${i}`} entry={entry} />
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </section>
  );
}
