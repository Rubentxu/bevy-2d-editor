/**
 * Headless node proof for the code-file intention decisions
 * (TASK-492, R11-C). Bundled and run by the shared TASK-403 Node
 * runner (`node tools/pipeline-inventory/node-proofs.mjs`), same
 * harness as `code-file-list-controller.test.ts`.
 *
 * Why this layer: `useCodeFiles`/`CodeEditor` are React and this
 * repo has no hook-rendering harness (no vitest). The race
 * decisions now live in `code-file-intent.ts` — the exact module
 * the hook and editor wire — so the orderings are proven here
 * against the real code with manually settled deferred promises,
 * and the Playwright spec covers the visible journeys.
 *
 * Scenarios (AC #1/#2/#3):
 * - open apply: only the latest intention over an untouched
 *   draft applies; a newer intention supersedes silently, an
 *   edit during the flight (revision, content, or draft) drops
 *   the reply while keeping the draft/destination
 * - save identity: reopening the same file resets revision to
 *   0 but never shares the previous draft's save key
 * - create auto-open: superseded creations stay in the catalog
 *   without opening; edits during creation block the auto-open
 *   on the forced path and whenever the draft is dirty now
 * - dialog gate: cancel/escape during the save flight blocks
 *   the continuation; double claims collapse to one; a failed
 *   save re-arms the same intention; superseding invalidates
 *   every claim for the previous id
 */

import {
  PendingIntentGate,
  decideCreateAutoOpen,
  decideOpenApply,
  saveAttemptKey,
  type IssuanceSnapshot,
} from "./code-file-intent";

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
  console.log(`ok ${assertions} - ${label}`);
}

// ── deferred promise ─────────────────────────────────────────────────

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (v: T) => void;
  reject: (e: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// ── open apply decisions ─────────────────────────────────────────────

function proofOpenApply(): void {
  const issued: IssuanceSnapshot = {
    intentId: 3,
    draftId: 7,
    revision: 2,
    content: "alpha",
  };
  eq(
    decideOpenApply(issued, { ...issued }),
    "apply",
    "open: untouched draft + latest intention applies",
  );
  eq(
    decideOpenApply(issued, { ...issued, intentId: 4 }),
    "drop-superseded",
    "open: newer navigation intention supersedes silently",
  );
  eq(
    decideOpenApply(issued, { ...issued, intentId: 4, revision: 9 }),
    "drop-superseded",
    "open: superseded wins over edited when both moved",
  );
  eq(
    decideOpenApply(issued, { ...issued, revision: 3 }),
    "drop-edited",
    "open: revision bump during flight drops (even if text returned)",
  );
  eq(
    decideOpenApply(issued, { ...issued, content: "alpha EDIT" }),
    "drop-edited",
    "open: typed text during flight drops the late reply",
  );
  eq(
    decideOpenApply(issued, { ...issued, draftId: 8 }),
    "drop-edited",
    "open: different draft identity drops the late reply",
  );
}

// ── save attempt identity ────────────────────────────────────────────

function proofSaveKey(): void {
  eq(
    saveAttemptKey("a.rs", 7, 2),
    saveAttemptKey("a.rs", 7, 2),
    "save key: same file+draft+revision dedups (TASK-469 slot)",
  );
  check(
    saveAttemptKey("a.rs", 7, 0) !== saveAttemptKey("a.rs", 8, 0),
    "save key: reopened same file at revision 0 never shares the old draft's slot",
  );
  check(
    saveAttemptKey("a.rs", 7, 0) !== saveAttemptKey("a.rs", 7, 1),
    "save key: next revision is a new attempt",
  );
  check(
    saveAttemptKey("a.rs", 7, 0) !== saveAttemptKey("b.rs", 7, 0),
    "save key: different file is a different attempt",
  );
}

// ── create auto-open decisions ───────────────────────────────────────

function proofCreateAutoOpen(): void {
  const base = {
    issuedIntentId: 5,
    currentIntentId: 5,
    issuedDraftId: 7,
    currentDraftId: 7,
    issuedRevision: 2,
    currentRevision: 2,
    force: false,
    dirtyNow: false,
  };
  eq(
    decideCreateAutoOpen(base),
    "open",
    "create: untouched intention auto-opens",
  );
  eq(
    decideCreateAutoOpen({ ...base, currentIntentId: 6 }),
    "skip-superseded",
    "create: later open superseded it (catalog keeps C, no focus steal)",
  );
  eq(
    decideCreateAutoOpen({ ...base, force: true, currentRevision: 3 }),
    "skip-edited",
    "create forced: edit during creation flight blocks auto-open",
  );
  eq(
    decideCreateAutoOpen({ ...base, currentRevision: 3, dirtyNow: true }),
    "skip-edited",
    "create unforced: edit leaving a dirty draft blocks auto-open",
  );
  eq(
    decideCreateAutoOpen({ ...base, currentRevision: 3, dirtyNow: false }),
    "open",
    "create unforced: edit that returned to saved text loses nothing",
  );
  eq(
    decideCreateAutoOpen({ ...base, force: true, currentDraftId: 8 }),
    "skip-edited",
    "create forced: draft replaced during flight blocks auto-open",
  );
}

// ── dialog gate: deferred-promise interleavings ──────────────────────

type Intent =
  | { intentId: number; kind: "open"; id: string }
  | { intentId: number; kind: "create"; name: string };

/**
 * Mirrors CodeEditor.handlePendingSave claim-for-claim: begin,
 * await the (deferred) strict save, then claim the continuation
 * for the id captured at begin time. Returns the claimed
 * continuation intent, or null when it must not run.
 */
async function saveFlow(
  gate: PendingIntentGate<Intent>,
  saveFlight: Deferred<void>,
): Promise<Intent | null> {
  const claimed = gate.beginSave();
  if (!claimed) return null;
  try {
    await saveFlight.promise;
  } catch {
    gate.failSave(claimed.intentId);
    return null;
  }
  return gate.claimSaveContinuation(claimed.intentId);
}

async function proofGate(): Promise<void> {
  // Happy path: continuation claimed exactly once.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    check(!gate.busy, "gate: pending is not busy");
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    check(gate.busy, "gate: resolving is busy");
    check(gate.beginSave() === null, "gate: second beginSave refused");
    flight.resolve();
    const claimed = await flow;
    eq(claimed?.intentId, 1, "gate: save success claims the continuation");
    check(gate.intent === null, "gate: claimed intent cleared");
    check(
      gate.claimSaveContinuation(1) === null,
      "gate: continuation cannot be claimed twice",
    );
  }

  // Cancel (mouse or Escape — same settle) during the flight.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "create", name: "c.rs" });
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    gate.cancel();
    check(gate.intent === null, "gate: cancel settles immediately");
    check(!gate.busy, "gate: cancel clears busy");
    flight.resolve();
    eq(
      await flow,
      null,
      "gate: save completing after cancel runs no continuation",
    );
    check(
      gate.beginSave() === null,
      "gate: cancelled intention cannot begin a save",
    );
  }

  // Failed save re-arms the same intention for retry (TASK-469).
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    flight.reject(new Error("injected write failure"));
    eq(await flow, null, "gate: failed save claims no continuation");
    eq(
      gate.intent?.intentId,
      1,
      "gate: failed save keeps the dialog intention",
    );
    check(!gate.busy, "gate: failed save clears busy for retry");
    const retry = deferred<void>();
    const retryFlow = saveFlow(gate, retry);
    retry.resolve();
    eq(
      (await retryFlow)?.intentId,
      1,
      "gate: retry after failure claims the continuation once",
    );
  }

  // Failure landing after cancel must not resurrect anything.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    gate.cancel();
    flight.reject(new Error("late failure"));
    eq(await flow, null, "gate: late failure after cancel claims nothing");
    check(
      gate.intent === null && gate.beginSave() === null,
      "gate: late failure after cancel does not resurrect the intention",
    );
  }

  // Supersede during the flight: old id dead, new id live.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    gate.open({ intentId: 2, kind: "create", name: "c.rs" });
    flight.resolve();
    eq(
      await flow,
      null,
      "gate: superseded save completion claims no continuation",
    );
    eq(
      gate.intent?.intentId,
      2,
      "gate: newest intention is the only live one",
    );
    const flight2 = deferred<void>();
    const flow2 = saveFlow(gate, flight2);
    flight2.resolve();
    eq(
      (await flow2)?.intentId,
      2,
      "gate: newest intention resolves normally",
    );
  }

  // Discard: claimed once, and not while a save owns resolution.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "create", name: "c.rs" });
    eq(
      gate.claimDiscard()?.intentId,
      1,
      "gate: discard claims the intention",
    );
    check(
      gate.claimDiscard() === null,
      "gate: second discard (double click) claims nothing",
    );
  }
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    const flight = deferred<void>();
    const flow = saveFlow(gate, flight);
    check(
      gate.claimDiscard() === null,
      "gate: discard refused while save is resolving",
    );
    flight.resolve();
    eq(
      (await flow)?.intentId,
      1,
      "gate: resolving save still owns the continuation",
    );
  }

  // Claims without a flight/begin are inert.
  {
    const gate = new PendingIntentGate<Intent>();
    check(
      gate.claimSaveContinuation(9) === null,
      "gate: continuation without beginSave claims nothing",
    );
    gate.open({ intentId: 1, kind: "open", id: "b.rs" });
    check(
      gate.claimSaveContinuation(1) === null,
      "gate: continuation while merely pending claims nothing",
    );
    gate.cancel();
    check(
      gate.beginSave() === null && gate.claimDiscard() === null,
      "gate: cancel while pending settles for good",
    );
  }
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofOpenApply();
  proofSaveKey();
  proofCreateAutoOpen();
  await proofGate();
  console.log(
    `CODE-FILE-INTENT NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
