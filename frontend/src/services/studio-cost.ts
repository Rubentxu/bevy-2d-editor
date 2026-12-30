/**
 * Studio-change cost attribution + residual-work ledger (TASK-790).
 *
 * Pure, framework-free module: percentile summaries over observable
 * samples, phase attribution between two measured revisions, and a
 * ledger that tracks teardowns (subscriptions, timers, listeners,
 * samplers) owned by a studio/inspector session so "nothing remains
 * after close" is a counted fact, not a claim.
 *
 * Honesty contract (AC3): every number here comes from a measurement
 * the caller actually made — open durations timed by StudioWindow,
 * bridge-call deltas from the typed lane counter in `bridge-call.ts`,
 * response byte sizes measured on the inspector's own payloads, and
 * frame times reported by the preview-metrics bridge. Nothing here
 * estimates GPU time or any other unmeasured quantity.
 *
 * Cost phases attributed on regression (AC3): `open` (ms to first
 * painted studio frame), `bridge` (typed-lane calls issued while a
 * studio was open), `bytes` (inspector response payload size), and
 * `slowFrames` (preview frames slower than SLOW_FRAME_MS).
 * `attributeRegression` names the phase with the largest relative
 * p95 increase so a reproducible regression is attributed to one
 * phase before it is accepted.
 */

/** A preview frame slower than this counts as a slow frame (~<20 fps). */
export const SLOW_FRAME_MS = 50;

/** Relative p95 increase below this is noise, not a regression. */
export const REGRESSION_EPSILON = 0.05;

export interface SampleSummary {
  readonly n: number;
  readonly min: number;
  readonly p50: number;
  readonly p95: number;
  readonly max: number;
}

/**
 * Nearest-rank percentile over an ascending copy of `values`.
 * n=0 yields 0 (callers surface n alongside, so an empty window is
 * never read as a measured zero).
 */
export function percentile(values: readonly number[], p: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.min(
    sorted.length,
    Math.max(1, Math.ceil((p / 100) * sorted.length)),
  );
  return sorted[rank - 1] as number;
}

export function summarizeSamples(values: readonly number[]): SampleSummary {
  if (values.length === 0) {
    return { n: 0, min: 0, p50: 0, p95: 0, max: 0 };
  }
  return {
    n: values.length,
    min: Math.min(...values),
    p50: percentile(values, 50),
    p95: percentile(values, 95),
    max: Math.max(...values),
  };
}

export function countSlowFrames(
  frameTimesMs: readonly number[],
  thresholdMs: number = SLOW_FRAME_MS,
): number {
  let slow = 0;
  for (const ms of frameTimesMs) if (ms > thresholdMs) slow += 1;
  return slow;
}

/** Byte length of a JSON payload as received/decoded by the inspector. */
export function responseBytes(payload: unknown): number {
  if (typeof payload === "string") return payload.length;
  try {
    return JSON.stringify(payload)?.length ?? 0;
  } catch {
    return 0;
  }
}

// ─── Phase attribution ──────────────────────────────────────────────────────

export type CostPhase = "open" | "bridge" | "bytes" | "slowFrames";

export interface PhaseSnapshots {
  readonly openMs: SampleSummary;
  readonly bridgeCalls: SampleSummary;
  readonly responseBytes: SampleSummary;
  readonly slowFrames: number;
}

export interface RegressionAttribution {
  readonly phase: CostPhase;
  readonly baselineP95: number;
  readonly candidateP95: number;
  readonly relativeIncrease: number;
  readonly summary: string;
}

/**
 * Attribute a regression to the phase whose p95 grew the most
 * (relative). `slowFrames` is a count, compared absolutely against
 * the baseline window. Returns null when no phase grew past
 * REGRESSION_EPSILON — noise is not attributed.
 */
export function attributeRegression(
  baseline: PhaseSnapshots,
  candidate: PhaseSnapshots,
): RegressionAttribution | null {
  const candidates: RegressionAttribution[] = [];
  const consider = (phase: CostPhase, base: number, cand: number): void => {
    if (base <= 0 && cand <= 0) return;
    const relativeIncrease = base > 0 ? (cand - base) / base : cand;
    if (relativeIncrease <= REGRESSION_EPSILON) return;
    candidates.push({
      phase,
      baselineP95: base,
      candidateP95: cand,
      relativeIncrease,
      summary: `${phase} p95 ${base} -> ${cand} (+${(relativeIncrease * 100).toFixed(1)}%)`,
    });
  };
  consider("open", baseline.openMs.p95, candidate.openMs.p95);
  consider("bridge", baseline.bridgeCalls.p95, candidate.bridgeCalls.p95);
  consider("bytes", baseline.responseBytes.p95, candidate.responseBytes.p95);
  consider("slowFrames", baseline.slowFrames, candidate.slowFrames);
  if (candidates.length === 0) return null;
  candidates.sort((a, b) => b.relativeIncrease - a.relativeIncrease);
  return candidates[0] as RegressionAttribution;
}

// ─── Residual-work ledger ───────────────────────────────────────────────────

/**
 * Tracks teardowns owned by a session label ("studio:atlas",
 * "inspector", …). `tracks return an untrack` that only unregisters;
 * `release(label)` runs every registered teardown exactly once and
 * removes the session; `activeCount` is the verifiable residual-work
 * count shown in Diagnóstico. The async-subscribe race (teardown
 * registered after the owner already unmounted) is handled by the
 * owner cancelling before registering — see the inspector fix.
 */
export class StudioWorkLedger {
  private readonly sessions = new Map<string, Set<() => void>>();

  track(label: string, teardown: () => void): () => void {
    let set = this.sessions.get(label);
    if (!set) {
      set = new Set();
      this.sessions.set(label, set);
    }
    set.add(teardown);
    let active = true;
    return () => {
      if (!active) return;
      active = false;
      set.delete(teardown);
      if (set.size === 0) this.sessions.delete(label);
    };
  }

  /** Run and drop every teardown of `label`. Returns residual count (0). */
  release(label: string): number {
    const set = this.sessions.get(label);
    if (!set) return 0;
    this.sessions.delete(label);
    for (const teardown of [...set]) {
      try {
        teardown();
      } catch {
        // A throwing teardown must not strand the remaining ones.
      }
    }
    return 0;
  }

  activeCount(label?: string): number {
    if (label !== undefined) return this.sessions.get(label)?.size ?? 0;
    let total = 0;
    for (const set of this.sessions.values()) total += set.size;
    return total;
  }

  labels(): string[] {
    return [...this.sessions.keys()];
  }
}

// ─── Recorder (module singleton fed by StudioWindow + inspector) ───────────

export interface StudioOpenSample {
  readonly studio: string;
  /** "initial" = first studio open of the session; "hot" = later opens. */
  readonly kind: "initial" | "hot";
  readonly openMs: number;
  readonly bridgeCallsDuringOpen: number;
}

export interface StudioCostSnapshot {
  readonly initialOpenMs: SampleSummary;
  readonly hotOpenMs: SampleSummary;
  readonly bridgeCallsPerOpen: SampleSummary;
  readonly responseBytes: SampleSummary;
  readonly slowFrameCount: number;
  readonly frameTimeSamples: number;
  readonly inspectorRefreshCount: number;
  readonly lastRefreshAtMs: number | null;
  readonly residualWork: number;
  readonly residualByLabel: Readonly<Record<string, number>>;
}

/**
 * Session-scoped recorder. StudioWindow records one sample per open;
 * the inspector records refresh payload sizes, frame times and its
 * refresh count. All state is in-memory and session-local: a reload
 * starts a clean window (stated in the Diagnóstico origin column).
 */
export class StudioCostRecorder {
  readonly ledger = new StudioWorkLedger();
  private readonly initialOpens: number[] = [];
  private readonly hotOpens: number[] = [];
  private readonly bridgePerOpen: number[] = [];
  private readonly bytesSamples: number[] = [];
  private readonly frameTimes: number[] = [];
  private refreshCount = 0;
  private lastRefreshAtMs: number | null = null;
  private seenStudioOpen = false;

  recordStudioOpen(sample: Omit<StudioOpenSample, "kind">): StudioOpenSample {
    const kind: StudioOpenSample["kind"] = this.seenStudioOpen
      ? "hot"
      : "initial";
    this.seenStudioOpen = true;
    (kind === "initial" ? this.initialOpens : this.hotOpens).push(
      sample.openMs,
    );
    this.bridgePerOpen.push(sample.bridgeCallsDuringOpen);
    return { ...sample, kind };
  }

  recordInspectorRefresh(input: {
    responseBytes: number;
    frameTimeMs: number | null;
    nowMs: number;
  }): void {
    this.refreshCount += 1;
    this.lastRefreshAtMs = input.nowMs;
    this.bytesSamples.push(input.responseBytes);
    if (input.frameTimeMs !== null && Number.isFinite(input.frameTimeMs)) {
      // Bounded window: keep the most recent 600 frame samples.
      this.frameTimes.push(input.frameTimeMs);
      if (this.frameTimes.length > 600) this.frameTimes.shift();
    }
  }

  snapshot(): StudioCostSnapshot {
    const residualByLabel: Record<string, number> = {};
    for (const label of this.ledger.labels()) {
      residualByLabel[label] = this.ledger.activeCount(label);
    }
    return {
      initialOpenMs: summarizeSamples(this.initialOpens),
      hotOpenMs: summarizeSamples(this.hotOpens),
      bridgeCallsPerOpen: summarizeSamples(this.bridgePerOpen),
      responseBytes: summarizeSamples(this.bytesSamples),
      slowFrameCount: countSlowFrames(this.frameTimes),
      frameTimeSamples: this.frameTimes.length,
      inspectorRefreshCount: this.refreshCount,
      lastRefreshAtMs: this.lastRefreshAtMs,
      residualWork: this.ledger.activeCount(),
      residualByLabel,
    };
  }

  /** Agent-readable measurement artifact (JSON-safe plain object). */
  buildArtifact(input: {
    revision: string;
    baselineRevision: string | null;
    scene: string;
    alternations: number;
    measuredAtIso: string;
  }): Record<string, unknown> {
    const snap = this.snapshot();
    return {
      task: "TASK-790",
      revision: input.revision,
      baselineRevision: input.baselineRevision,
      scene: input.scene,
      alternations: input.alternations,
      measuredAt: input.measuredAtIso,
      unit: {
        openMs:
          "milliseconds from studio invocation to first painted frame (requestAnimationFrame in StudioWindow)",
        bridgeCalls:
          "typed bridge-lane calls (callBridge/callBridgeSync in bridge-call.ts) issued between studio open and close",
        responseBytes:
          "bytes of JSON.stringify length of the inspector metrics+mapping payloads per refresh",
        frameTimeMs:
          "preview frame time reported by get_preview_metrics_wasm; slow frame = frameTimeMs > 50",
      },
      initialOpenMs: snap.initialOpenMs,
      hotOpenMs: snap.hotOpenMs,
      bridgeCallsPerOpen: snap.bridgeCallsPerOpen,
      responseBytes: snap.responseBytes,
      slowFrames: {
        count: snap.slowFrameCount,
        sampledFrames: snap.frameTimeSamples,
        thresholdMs: SLOW_FRAME_MS,
      },
      inspectorRefreshes: snap.inspectorRefreshCount,
      residualAfterClose: snap.residualWork,
      residualByLabel: snap.residualByLabel,
      gpuTimeMs: null,
      gpuTimeNote:
        "not measured: no GPU timing is claimed anywhere (TASK-790 AC3)",
    };
  }
}

/** Shared recorder for the running editor session. */
export const studioCost = new StudioCostRecorder();
