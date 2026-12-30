/**
 * Headless node proof for the studio-cost module (TASK-790).
 * Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile all`),
 * same harness as the other `*.test.ts` proofs.
 *
 * Pins:
 * - percentile/summary math (nearest-rank, empty window never
 *   reads as a measured zero because n travels alongside);
 * - slow-frame counting at the documented 50 ms threshold;
 * - response byte sizing on the inspector payload shapes;
 * - phase attribution: a regression in open cost is attributed to
 *   `open`, a bridge-call regression to `bridge`, noise (<5%) to
 *   no phase (AC3: attribute before accepting);
 * - recorder split: first studio open is "initial load", later
 *   opens are "hot swap" (AC1);
 * - residual work (AC3): ledger counts are zero after release,
 *   including the teardown-run-once and throwing-teardown cases,
 *   and the recorder snapshot after a closed studio session
 *   reports zero studio residual.
 */

import {
  attributeRegression,
  countSlowFrames,
  percentile,
  responseBytes,
  StudioCostRecorder,
  StudioWorkLedger,
  summarizeSamples,
  SLOW_FRAME_MS,
  type PhaseSnapshots,
} from "./studio-cost";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
}

// ── percentiles ─────────────────────────────────────────────────────

eq(percentile([], 50), 0, "empty percentile is 0 (n distinguishes it)");
eq(percentile([42], 95), 42, "single-sample p95");
eq(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 50), 5, "p50 of 1..10");
eq(percentile([10, 1, 5, 3], 95), 10, "p95 of unsorted picks max rank");
eq(percentile([10, 1, 5, 3], 50), 3, "p50 nearest-rank of 4 picks 2nd");
const hundred = Array.from({ length: 100 }, (_, i) => i + 1);
eq(percentile(hundred, 95), 95, "p95 of 1..100");
eq(
  summarizeSamples([]),
  { n: 0, min: 0, p50: 0, p95: 0, max: 0 },
  "empty summary",
);
eq(
  summarizeSamples([5, 1, 9]),
  { n: 3, min: 1, p50: 5, p95: 9, max: 9 },
  "summary of [5,1,9]",
);

// ── slow frames + response bytes ────────────────────────────────────

eq(SLOW_FRAME_MS, 50, "slow-frame threshold is 50 ms");
eq(
  countSlowFrames([10, 50, 50.01, 120, 16]),
  2,
  "slow frames are strictly >50ms",
);
eq(countSlowFrames([]), 0, "no frames, no slow frames");
eq(responseBytes('{"a":1}'), 7, "string payload bytes = length");
eq(responseBytes({ a: 1 }), 7, "object payload bytes = JSON length");
eq(responseBytes([{ fps: 60 }]), 12, "array payload bytes = JSON length");

// ── phase attribution ───────────────────────────────────────────────

function phases(overrides: Partial<PhaseSnapshots> = {}): PhaseSnapshots {
  return {
    openMs: summarizeSamples([100, 110, 120]),
    bridgeCalls: summarizeSamples([4, 5, 6]),
    responseBytes: summarizeSamples([900, 1000, 1100]),
    slowFrames: 1,
    ...overrides,
  };
}
const base = phases();
eq(
  attributeRegression(base, phases()),
  null,
  "identical windows: no attribution",
);
eq(
  attributeRegression(
    base,
    phases({ openMs: summarizeSamples([200, 220, 240]) }),
  )?.phase,
  "open",
  "open-cost doubling attributes to open",
);
eq(
  attributeRegression(
    base,
    phases({ bridgeCalls: summarizeSamples([40, 50, 60]) }),
  )?.phase,
  "bridge",
  "bridge-call explosion attributes to bridge",
);
eq(
  attributeRegression(
    base,
    phases({ responseBytes: summarizeSamples([9000, 10000, 11000]) }),
  )?.phase,
  "bytes",
  "payload growth attributes to bytes",
);
eq(
  attributeRegression(base, phases({ slowFrames: 9 }))?.summary,
  "slowFrames p95 1 -> 9 (+800.0%)",
  "slow-frame growth attributes to slowFrames",
);
eq(
  attributeRegression(
    base,
    phases({ openMs: summarizeSamples([102, 112, 122]) }),
  ),
  null,
  "sub-5% wobble is noise, not attributed",
);

// ── residual-work ledger ────────────────────────────────────────────

{
  const ledger = new StudioWorkLedger();
  let runs = 0;
  ledger.track("studio:atlas", () => {
    runs += 1;
  });
  ledger.track("studio:atlas", () => {
    runs += 10;
  });
  ledger.track("inspector:poll-timer", () => {
    runs += 100;
  });
  eq(ledger.activeCount(), 3, "ledger counts live teardowns");
  eq(ledger.activeCount("studio:atlas"), 2, "per-label count");
  eq(ledger.release("studio:atlas"), 0, "release returns zero residual");
  eq(runs, 11, "release ran both studio teardowns once");
  eq(ledger.activeCount("studio:atlas"), 0, "studio label empty after release");
  eq(ledger.activeCount(), 1, "other labels untouched");

  const untrack = ledger.track("inspector:poll-timer", () => {
    runs += 1000;
  });
  untrack();
  untrack();
  eq(
    ledger.activeCount("inspector:poll-timer"),
    1,
    "double untrack is a no-op",
  );
  eq(runs, 11, "untrack does not run the teardown");

  ledger.track("inspector:poll-timer", () => {
    throw new Error("boom");
  });
  let afterThrow = 0;
  ledger.track("inspector:poll-timer", () => {
    afterThrow += 1;
  });
  ledger.release("inspector:poll-timer");
  eq(afterThrow, 1, "throwing teardown does not strand later ones");
  eq(ledger.activeCount(), 0, "ledger fully drained");
  eq(ledger.release("never-registered"), 0, "releasing unknown label is zero");
}

// ── recorder: initial-vs-hot split + zero residual after close ──────

{
  const rec = new StudioCostRecorder();
  const untrack = rec.ledger.track("studio:rig", () => {});
  const first = rec.recordStudioOpen({
    studio: "rig",
    openMs: 300,
    bridgeCallsDuringOpen: 12,
  });
  eq(first.kind, "initial", "first open of the session is initial load");
  eq(rec.snapshot().residualWork, 1, "studio session alive while open");
  untrack();
  for (let i = 0; i < 29; i += 1) {
    rec.recordStudioOpen({
      studio: "atlas",
      openMs: 40 + i,
      bridgeCallsDuringOpen: 3,
    });
  }
  const snap = rec.snapshot();
  eq(snap.initialOpenMs.n, 1, "one initial-load sample");
  eq(snap.initialOpenMs.p50, 300, "initial load p50 is the first open");
  eq(snap.hotOpenMs.n, 29, "29 hot-swap samples after the first");
  eq(snap.bridgeCallsPerOpen.n, 30, "bridge calls recorded for all 30 opens");
  eq(snap.residualWork, 0, "zero residual work after studio close");
  eq(
    Object.keys(snap.residualByLabel).filter((k) => k.startsWith("studio:")),
    [],
    "no studio labels remain in the ledger",
  );

  rec.recordInspectorRefresh({
    responseBytes: 1234,
    frameTimeMs: 16,
    nowMs: 1000,
  });
  rec.recordInspectorRefresh({
    responseBytes: 1250,
    frameTimeMs: 80,
    nowMs: 2000,
  });
  const snap2 = rec.snapshot();
  eq(snap2.inspectorRefreshCount, 2, "inspector refreshes counted");
  eq(snap2.responseBytes.p95, 1250, "response bytes summarized");
  eq(snap2.slowFrameCount, 1, "one slow frame in the window");
  eq(snap2.lastRefreshAtMs, 2000, "last refresh timestamp recorded");

  const artifact = rec.buildArtifact({
    revision: "candidate-rev",
    baselineRevision: "base-rev",
    scene: "task790-scene",
    alternations: 30,
    measuredAtIso: "2026-12-30T00:00:00.000Z",
  });
  eq(artifact.task, "TASK-790", "artifact names the task");
  eq(artifact.alternations, 30, "artifact records 30 alternations");
  eq(artifact.gpuTimeMs, null, "artifact claims no GPU time");
  eq(artifact.residualAfterClose, 0, "artifact residual is zero after close");
  check(
    JSON.stringify(artifact).includes("hotOpenMs"),
    "artifact is agent-readable JSON with hotOpenMs",
  );
}

console.log(`studio-cost proof: ${assertions} assertions passed`);
