import { useEffect, useState, useCallback, useRef } from "react";
import {
  PreviewMetrics,
  PreviewMappingEntry,
  PreviewProvenance,
  getPreviewMetrics,
  getPreviewMapping,
  getPreviewProvenance,
  getRuntimeDeltas,
  discardRuntimeDeltas,
} from "../services/scene-assets";
import { useHotReloadStatus } from "../hooks/useHotReloadStatus";
import type { HotReloadEvent } from "../services/hot-reload";
import {
  useLogicActivation,
  type RebuildCause,
} from "../hooks/useLogicActivation";
import {
  callBridge,
  callBridgeSync,
  getTypedBridgeCallCount,
} from "../services/bridge-call";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";
import {
  studioCost,
  responseBytes,
  SLOW_FRAME_MS,
  type SampleSummary,
  type StudioCostSnapshot,
} from "../services/studio-cost";

/** TASK-790 Diagnóstico formatting: p50/p95 pair with its sample count. */
function formatSummary(s: SampleSummary, unit: string): string {
  if (s.n === 0) return `— (n=0)`;
  return `p50 ${s.p50.toFixed(1)} ${unit} · p95 ${s.p95.toFixed(1)} ${unit} (n=${s.n})`;
}

interface Props {
  /** Optional callback to jump back to the source scene/asset for a given stable ID. */
  onJumpToSource?: (stableId: string) => void;
}

/**
 * TASK-366: one readable sentence per rebuild cause for the main
 * line; the exact bridge kind (`Last rebuild: user_edit`, …) stays
 * in the collapsed details below so diagnostics keep the precise
 * text without leading with internal keys on the first screen.
 */
function describeRebuildCause(kind: string): string {
  switch (kind) {
    case "user_edit":
      return "after your edit";
    case "hot_reload":
      return "after a file change";
    case "play_mode_enter":
      return "when Play mode started";
    case "play_mode_exit":
      return "when Play mode ended";
    case "scene_switch":
      return "when switching scenes";
    case "asset_resync":
      return "when re-syncing an asset";
    default:
      return "";
  }
}

function rebuildCausePayload(cause: RebuildCause): string {
  switch (cause.kind) {
    case "user_edit":
      return cause.command_id ? `command_id: ${cause.command_id}` : "";
    case "hot_reload":
      return cause.file_id ? `file_id: ${cause.file_id}` : "";
    case "scene_switch":
      return `from: ${cause.from} to: ${cause.to}`;
    case "asset_resync":
      return cause.asset_ref ? `asset_ref: ${cause.asset_ref}` : "";
    default:
      return "";
  }
}

/** TASK-356: activation-ring timestamps (folded in from the removed
 * RuntimeCausalityPanel). */
function formatActivationTimestamp(ms: number): string {
  try {
    return new Date(ms).toISOString();
  } catch {
    return `+${ms}ms`;
  }
}

/** In-memory ring buffer for hot-reload events (last 20). */
const MAX_EVENTS = 20;

/**
 * RuntimePreviewInspector — renders the live preview metrics + mapping
 * list. Refresh is event-driven on scene changes plus a justified
 * ≥1 s degraded poll for continuous FPS telemetry (TASK-340; was
 * 500 ms). StableId-only on the editor side; no Bevy Entity IDs are
 * exposed.
 *
 * v2 extensions:
 * - Last rebuild cause
 * - Hot-reload events timeline (subscribe to useHotReloadStatus)
 * - Logic activation summaries
 * - Runtime-facing warnings
 * - Jump-back-to-source affordances
 */
export default function RuntimePreviewInspector({ onJumpToSource }: Props) {
  const [metrics, setMetrics] = useState<PreviewMetrics | null>(null);
  const [mapping, setMapping] = useState<PreviewMappingEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [provenance, setProvenance] = useState<{
    stableId: string;
    data: PreviewProvenance;
  } | null>(null);
  // PR4 correction: use useLogicActivation hook instead of inline (window as any) cast
  // TASK-356: this inspector is the single causality home — it also
  // consumes `events` (the activation ring the orphan
  // RuntimeCausalityPanel used to render).
  // TASK-790: hidden-view pause. While a studio covers the scene
  // shell (display:none chain — the root has no client rects), the
  // 1 s sampler and the logic poll must not keep querying the bridge
  // from a covered view. Merely below the fold inside its own scroll
  // container still counts as visible: the rects exist, and pausing
  // there would strand warnings/metrics until the user scrolls.
  // ResizeObserver is absent only in non-DOM test envs, where
  // sampling stays on.
  const rootRef = useRef<HTMLDivElement>(null);
  const [viewVisible, setViewVisible] = useState(true);
  const viewVisibleRef = useRef(true);
  useEffect(() => {
    const el = rootRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const update = () => {
      const visible = el.getClientRects().length > 0;
      viewVisibleRef.current = visible;
      setViewVisible(visible);
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    const untrack = studioCost.ledger.track("inspector:resize-observer", () =>
      ro.disconnect(),
    );
    return () => {
      untrack();
      ro.disconnect();
    };
  }, []);

  const {
    events,
    legacy: logicLog,
    rebuildCause,
    meta: logicTelemetry,
  } = useLogicActivation({
    // TASK-340: ≥1 s (was 500 ms; the hook also clamps to a 1 s floor).
    pollIntervalMs: 1000,
    enabled: viewVisible,
  });
  const [hotReloadEvents, setHotReloadEvents] = useState<HotReloadEvent[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  // TASK-788 AC3: pending runtime deltas awaiting apply-back.
  // Discarding them (cancel) preserves the authored document.
  const [deltaCount, setDeltaCount] = useState<number>(0);
  // TASK-790 Diagnóstico snapshot, refreshed with every inspector
  // refresh so the rows below always show measured session values.
  const [diagSnap, setDiagSnap] = useState<StudioCostSnapshot>(() =>
    studioCost.snapshot(),
  );
  const [typedBridgeCalls, setTypedBridgeCalls] = useState<number>(0);
  const [showTimeline, setShowTimeline] = useState(false);
  const eventBuffer = useRef<HotReloadEvent[]>([]);

  const { lastReloadedAt } = useHotReloadStatus();

  const refresh = useCallback(async () => {
    try {
      const [m, mp] = await Promise.all([
        getPreviewMetrics(),
        getPreviewMapping(),
      ]);
      // TASK-788: pending apply-back deltas ride the same refresh.
      try {
        const deltas = await getRuntimeDeltas();
        setDeltaCount((prev) =>
          prev === deltas.length ? prev : deltas.length,
        );
      } catch {
        // Bridge seam absent (tests without WASM): keep last count.
      }
      // Equality guards (TASK-340): unchanged payloads keep the
      // previous references so polls/events never re-render idly.
      setMetrics((prev) =>
        prev &&
        Math.round(prev.fps * 10) === Math.round(m.fps * 10) &&
        Math.round(prev.frame_time_ms * 100) ===
          Math.round(m.frame_time_ms * 100) &&
        prev.rebuild_count === m.rebuild_count &&
        JSON.stringify(prev.warnings) === JSON.stringify(m.warnings)
          ? prev
          : m,
      );
      setMapping((prev) =>
        JSON.stringify(prev) === JSON.stringify(mp) ? prev : mp,
      );
      setError(null);

      // TASK-790: observable-cost sample for Diagnóstico — payload
      // sizes as decoded here, the preview frame time as reported,
      // and the typed-lane bridge counter as of this refresh.
      studioCost.recordInspectorRefresh({
        responseBytes: responseBytes(m) + responseBytes(mp),
        frameTimeMs: m.frame_time_ms,
        nowMs: Date.now(),
      });
      setDiagSnap(studioCost.snapshot());
      setTypedBridgeCalls(getTypedBridgeCallCount());

      // Runtime-facing warnings from metrics (demoted from errors)
      if (m && m.warnings && m.warnings.length > 0) {
        setWarnings((prev) =>
          JSON.stringify(prev) === JSON.stringify(m.warnings)
            ? prev
            : m.warnings!,
        );
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  // TASK-340: immediate refresh on scene changes (mapping moves with
  // edits) + justified ≥1 s degraded poll for live FPS telemetry.
  // TASK-790: the degraded poll pauses while the view is hidden
  // (studio covering the scene, panel off-screen); scene-changed
  // still refreshes immediately so a change made visible-side is
  // never missed, and becoming visible again refreshes via the
  // effect re-run below.
  useEffect(() => {
    void refresh();
    const onSceneChanged = () => void refresh();
    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    const untrackListener = studioCost.ledger.track(
      "inspector:scene-changed-listener",
      () => window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged),
    );
    if (!viewVisible) {
      return () => {
        untrackListener();
        window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      };
    }
    const id = setInterval(() => {
      if (viewVisibleRef.current) void refresh();
    }, 1000);
    const untrackTimer = studioCost.ledger.track("inspector:poll-timer", () =>
      clearInterval(id),
    );
    return () => {
      untrackListener();
      untrackTimer();
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      clearInterval(id);
    };
  }, [refresh, viewVisible]);

  // Subscribe to hot-reload events for the timeline.
  // TASK-790: the async import can resolve after unmount; the
  // cancelled flag unsubscribes immediately in that case instead of
  // leaking a subscription the cleanup already missed.
  useEffect(() => {
    let cancelled = false;
    let sourceUnsub: (() => void) | null = null;
    let assetUnsub: (() => void) | null = null;
    let untrackSource: (() => void) | null = null;
    let untrackAsset: (() => void) | null = null;
    (async () => {
      const { subscribe } = await import("../services/hot-reload");
      const onEvent = (event: HotReloadEvent) => {
        eventBuffer.current = [
          ...eventBuffer.current.slice(-MAX_EVENTS + 1),
          event,
        ];
        setHotReloadEvents([...eventBuffer.current]);
      };
      const s = subscribe("hot-reload-source", onEvent);
      const a = subscribe("hot-reload-asset", onEvent);
      if (cancelled) {
        s();
        a();
        return;
      }
      sourceUnsub = s;
      assetUnsub = a;
      untrackSource = studioCost.ledger.track("inspector:hot-reload-source", s);
      untrackAsset = studioCost.ledger.track("inspector:hot-reload-asset", a);
    })();
    return () => {
      cancelled = true;
      untrackSource?.();
      untrackAsset?.();
      sourceUnsub?.();
      assetUnsub?.();
    };
  }, []);

  const handleShowProvenance = useCallback(async (stableId: string) => {
    try {
      const data = await getPreviewProvenance(stableId);
      if (data === null) {
        setProvenance(null);
        return;
      }
      setProvenance({ stableId, data });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  const studioResidual = Object.entries(diagSnap.residualByLabel)
    .filter(([label]) => label.startsWith("studio:"))
    .reduce((sum, [, count]) => sum + count, 0);

  return (
    <div
      ref={rootRef}
      className="runtime-preview-inspector"
      data-testid="runtime-preview-inspector"
    >
      <header className="rpi-header">
        <h3>Runtime Preview</h3>
        {error && (
          <span className="rpi-error" data-testid="rpi-error" title={error}>
            error
          </span>
        )}
      </header>

      {metrics && (
        <dl className="rpi-metrics" data-testid="rpi-metrics">
          <div className="rpi-metric">
            <dt>FPS</dt>
            <dd data-testid="rpi-fps">{metrics.fps.toFixed(1)}</dd>
          </div>
          <div className="rpi-metric">
            <dt>Frame</dt>
            <dd data-testid="rpi-frame-time">
              {metrics.frame_time_ms.toFixed(2)} ms
            </dd>
          </div>
          <div className="rpi-metric">
            <dt>Rebuilds</dt>
            <dd data-testid="rpi-rebuilds">{metrics.rebuild_count}</dd>
          </div>
        </dl>
      )}

      {/* TASK-790 AC1/AC3: Diagnóstico — only observable metrics, each
          with unit, interval/window and origin. Initial load (first
          studio open of the session) is separated from hot swap
          (later opens). GPU time is never shown: it is not measured. */}
      <div className="rpi-diagnostics" data-testid="rpi-diagnostics">
        <h4>Diagnostics</h4>
        <table className="rpi-diag-table">
          <thead>
            <tr>
              <th>Metric</th>
              <th>Value</th>
              <th>Unit</th>
              <th>Interval</th>
              <th>Origin</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>Frame rate</td>
              <td data-testid="rpi-diag-fps">
                {metrics ? metrics.fps.toFixed(1) : "—"}
              </td>
              <td>frames/s</td>
              <td>last refresh (1 s poll)</td>
              <td>get_preview_metrics_wasm</td>
            </tr>
            <tr>
              <td>Frame time</td>
              <td data-testid="rpi-diag-frame-time">
                {metrics ? metrics.frame_time_ms.toFixed(2) : "—"}
              </td>
              <td>ms</td>
              <td>last refresh (1 s poll)</td>
              <td>get_preview_metrics_wasm</td>
            </tr>
            <tr>
              <td>Studio open — initial load</td>
              <td data-testid="rpi-diag-initial-open">
                {formatSummary(diagSnap.initialOpenMs, "ms")}
              </td>
              <td>ms</td>
              <td>first open of session</td>
              <td>StudioWindow mount → first frame</td>
            </tr>
            <tr>
              <td>Studio open — hot swap</td>
              <td data-testid="rpi-diag-hot-open">
                {formatSummary(diagSnap.hotOpenMs, "ms")}
              </td>
              <td>ms</td>
              <td>later opens of session</td>
              <td>StudioWindow mount → first frame</td>
            </tr>
            <tr>
              <td>Bridge calls per studio open</td>
              <td data-testid="rpi-diag-bridge-per-open">
                {formatSummary(diagSnap.bridgeCallsPerOpen, "calls")}
              </td>
              <td>calls</td>
              <td>studio open window</td>
              <td>callBridge/callBridgeSync counter</td>
            </tr>
            <tr>
              <td>Bridge calls (typed lane, session)</td>
              <td data-testid="rpi-diag-bridge-calls">{typedBridgeCalls}</td>
              <td>calls</td>
              <td>session</td>
              <td>callBridge/callBridgeSync counter</td>
            </tr>
            <tr>
              <td>Response size per refresh</td>
              <td data-testid="rpi-diag-response-bytes">
                {formatSummary(diagSnap.responseBytes, "bytes")}
              </td>
              <td>bytes</td>
              <td>per inspector refresh</td>
              <td>JSON length of metrics+mapping payloads</td>
            </tr>
            <tr>
              <td>Slow frames</td>
              <td data-testid="rpi-diag-slow-frames">
                {diagSnap.slowFrameCount} / {diagSnap.frameTimeSamples}
              </td>
              <td>frames</td>
              <td>session (last 600 samples)</td>
              <td>frame_time_ms &gt; {SLOW_FRAME_MS} ms, preview metrics</td>
            </tr>
            <tr>
              <td>Residual studio work after close</td>
              <td data-testid="rpi-diag-residual">{studioResidual}</td>
              <td>active sessions</td>
              <td>at last refresh</td>
              <td>StudioWorkLedger (studio-cost.ts)</td>
            </tr>
            <tr>
              <td>Hidden-view sampling</td>
              <td data-testid="rpi-diag-sampling-state">
                {viewVisible ? "active" : "paused (hidden)"}
              </td>
              <td>state</td>
              <td>live</td>
              <td>client rects of this inspector (display:none chain)</td>
            </tr>
          </tbody>
        </table>
        <p className="rpi-diag-gpu-note" data-testid="rpi-diag-gpu-note">
          GPU time: not measured — no GPU figure is shown without a
          measurement.
        </p>
      </div>

      {/* Last rebuild cause — TASK-366: readable main line, exact
          bridge kind preserved in the collapsed diagnostic details. */}
      {rebuildCause && (
        <div className="rpi-rebuild-cause" data-testid="rpi-rebuild-cause">
          <span className="rpi-rebuild-cause-label">Last rebuilt</span>{" "}
          <span className="rpi-rebuild-cause-value">
            {describeRebuildCause(rebuildCause.kind)}
          </span>
          <details
            className="rpi-rebuild-diagnostic"
            data-testid="rpi-rebuild-diagnostic"
          >
            <summary>Rebuild details</summary>
            <span>
              Last rebuild: {rebuildCause.kind}
              {rebuildCausePayload(rebuildCause) !== "" &&
                ` · ${rebuildCausePayload(rebuildCause)}`}
            </span>
          </details>
        </div>
      )}

      {/* Runtime-facing warnings */}
      {warnings.length > 0 && (
        <div className="rpi-warnings" data-testid="rpi-warnings">
          <h4 className="rpi-warnings-title">⚠ Warnings</h4>
          <ul className="rpi-warnings-list">
            {warnings.map((w, i) => (
              <li
                key={i}
                className="rpi-warning-item"
                data-testid={`rpi-warning-${i}`}
              >
                {w}
              </li>
            ))}
          </ul>
        </div>
      )}

      {/* Logic activation summaries */}
      {logicLog && (
        <div className="rpi-logic-summary" data-testid="rpi-logic-summary">
          <h4>Logic State</h4>
          <dl className="rpi-logic-dl">
            <div className="rpi-logic-entry">
              <dt>Log size</dt>
              <dd data-testid="rpi-logic-size">{logicLog.size}</dd>
            </div>
            <div className="rpi-logic-entry">
              <dt>Cursor</dt>
              <dd data-testid="rpi-logic-cursor">{logicLog.cursor}</dd>
            </div>
            <div className="rpi-logic-entry">
              <dt>Undo (logic graph)</dt>
              <dd data-testid="rpi-logic-undo">
                {logicLog.can_undo ? "yes" : "no"}
              </dd>
            </div>
            <div className="rpi-logic-entry">
              <dt>Redo (logic graph)</dt>
              <dd data-testid="rpi-logic-redo">
                {logicLog.can_redo ? "yes" : "no"}
              </dd>
            </div>
          </dl>
        </div>
      )}

      {/* TASK-429: stale telemetry — last known values preserved after a
          failed poll cycle; the cause comes from the hook's meta. */}
      {logicTelemetry.stale && (
        <div className="rpi-logic-stale" data-testid="rpi-logic-stale">
          Logic telemetry stale
          {logicTelemetry.error ? `: ${logicTelemetry.error}` : ""} — showing
          last known values.
        </div>
      )}

      {/* TASK-356: logic activation ring (newest first) — folded in
          from the removed RuntimeCausalityPanel; renders only when
          the ring has entries, like the other causality sections. */}
      {events.length > 0 && (
        <div className="rpi-activation-ring">
          <h4>Logic activations</h4>
          <ul data-testid="rpi-activation-events">
            {[...events].reverse().map((event, idx) => (
              <li key={`${event.node_id}-${event.triggered_at_ms}-${idx}`}>
                <code>{event.node_id}</code> at{" "}
                {formatActivationTimestamp(event.triggered_at_ms)}
                {event.payload_summary ? (
                  <span> — {event.payload_summary}</span>
                ) : null}
              </li>
            ))}
          </ul>
        </div>
      )}

      {/* Hot-reload events timeline toggle */}
      <div className="rpi-timeline-toggle">
        <button
          type="button"
          className="rpi-timeline-toggle-btn"
          onClick={() => setShowTimeline((v) => !v)}
          data-testid="rpi-timeline-toggle"
        >
          {showTimeline ? "▼" : "▶"} Hot-reload Events
          {hotReloadEvents.length > 0 && (
            <span className="rpi-event-count" data-testid="rpi-event-count">
              {hotReloadEvents.length}
            </span>
          )}
        </button>
      </div>

      {showTimeline && (
        <div className="rpi-timeline" data-testid="rpi-timeline">
          {hotReloadEvents.length === 0 ? (
            <p className="rpi-timeline-empty">No events yet</p>
          ) : (
            <ul className="rpi-timeline-list">
              {hotReloadEvents.map((ev, i) => (
                <li
                  key={i}
                  className="rpi-timeline-item"
                  data-testid={`rpi-timeline-item-${i}`}
                >
                  <span className="rpi-timeline-type">
                    {ev.type === "hot-reload-source" ? "src" : "asset"}
                  </span>
                  <span className="rpi-timeline-detail">
                    {ev.type === "hot-reload-source" ? ev.fileId : ev.assetId}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* TASK-788 AC3: cancel the apply-back — dropping the
          pending runtime deltas preserves the authored document.
          Entering Play again also starts without them. */}
      <div className="rpi-runtime-changes" data-testid="rpi-runtime-changes">
        <h4>Runtime changes</h4>
        <p>
          <span data-testid="rpi-delta-count">{deltaCount}</span> pending
          runtime change{deltaCount === 1 ? "" : "s"} from the last Play run.
          Discarding keeps your scene exactly as authored.
        </p>
        <button
          type="button"
          className="rpi-discard-deltas-btn"
          data-testid="rpi-discard-deltas"
          disabled={deltaCount === 0}
          onClick={() => {
            void discardRuntimeDeltas()
              .then(() => setDeltaCount(0))
              .catch(() => {});
          }}
        >
          Discard runtime changes
        </button>
      </div>

      <h4>Projected Instances</h4>
      {mapping.length === 0 ? (
        <p className="rpi-empty" data-testid="rpi-empty">
          No Scene Instances projected. Place a Scene Asset to see the mapping.
        </p>
      ) : (
        <ul className="rpi-list" data-testid="rpi-list">
          {mapping.map((m) => (
            <li
              key={m.stable_id}
              className="rpi-row"
              data-testid={`rpi-row-${m.stable_id}`}
            >
              <button
                className="rpi-row-btn"
                onClick={() => handleShowProvenance(m.stable_id)}
                data-testid={`rpi-row-btn-${m.stable_id}`}
              >
                <span className="rpi-row-name">{m.stable_id}</span>
                <span className="rpi-row-asset">{m.asset_ref}</span>
                <span className="rpi-row-count">{m.component_count} comp</span>
              </button>
              {onJumpToSource && (
                <button
                  type="button"
                  className="rpi-jump-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    onJumpToSource(m.stable_id);
                  }}
                  data-testid={`rpi-jump-btn-${m.stable_id}`}
                  title="Jump back to source"
                >
                  ↩
                </button>
              )}
            </li>
          ))}
        </ul>
      )}

      {provenance && (
        <section
          className="rpi-provenance"
          data-testid={`rpi-provenance-${provenance.stableId}`}
        >
          <header className="rpi-provenance-header">
            <h4>Provenance: {provenance.stableId}</h4>
            <button
              className="rpi-provenance-close"
              onClick={() => setProvenance(null)}
              aria-label={`Close provenance for ${provenance.stableId}`}
              data-testid="rpi-provenance-close"
            >
              ×
            </button>
          </header>
          <dl>
            <div>
              <dt>Local ID</dt>
              <dd>{provenance.data.local_id}</dd>
            </div>
            <div>
              <dt>Asset Ref</dt>
              <dd>{provenance.data.asset_ref}</dd>
            </div>
            <div>
              <dt>From Instance</dt>
              <dd>{provenance.data.is_from_instance ? "yes" : "no"}</dd>
            </div>
          </dl>
          <h5>Components</h5>
          <ul>
            {provenance.data.components.map((c) => (
              <li key={c}>{c}</li>
            ))}
          </ul>
          {/* TASK-356: §6 causality edges — folded in from the removed
              RuntimeCausalityPanel (whose no-arg snapshot call never
              matched this per-instance bridge contract). */}
          {provenance.data.causality_edges &&
            provenance.data.causality_edges.length > 0 && (
              <>
                <h5>Causality edges</h5>
                <ul data-testid="rpi-provenance-edges">
                  {provenance.data.causality_edges.map((edge, i) => (
                    <li key={`${edge.target_stable_id}-${i}`}>
                      <em>{edge.edge_kind}</em> →{" "}
                      <code>{edge.target_stable_id}</code>
                    </li>
                  ))}
                </ul>
              </>
            )}
          {onJumpToSource && (
            <button
              type="button"
              className="rpi-jump-source-btn"
              onClick={() => {
                onJumpToSource(provenance.stableId);
              }}
              data-testid={`rpi-jump-source-${provenance.stableId}`}
            >
              Jump back to source
            </button>
          )}
        </section>
      )}
    </div>
  );
}
