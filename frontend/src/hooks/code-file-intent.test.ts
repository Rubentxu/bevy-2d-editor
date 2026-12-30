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
 * - unified active draft (TASK-518): one snapshot identity
 *   governs text, dirty and async diagnostics — a late save/
 *   create/delete diagnostic publishes only for its exact live
 *   draft revision (or live draft for changed-during-save
 *   verdicts); a late delete applies only as the latest
 *   intention and never clears a newer diagnostic; save/delete
 *   serialize on one tail with a draft tombstone so a queued
 *   save cannot recreate a deleted file; same-tick edits are
 *   captured from the live draft, and re-clicking the active
 *   file while another open is in flight is an explicit stay
 * - code-leave flow (TASK-510): the AppShell trio reuses the same
 *   gate — lazy offer capturing the deferred target, save and
 *   discard sharing the single flight slot, cancel during either
 *   flight blocking the leave, failure re-arming the same target
 */

import {
  PendingIntentGate,
  clampSelectionOffsets,
  decideCreateAutoOpen,
  decideSaveConflict,
  decideSessionRestore,
  decideDeleteApply,
  decideDiagnosticPublish,
  decideDraftDiagnosticPublish,
  decideOpenApply,
  decideOpenRequest,
  decideSaveWriteAfterDelete,
  isDraftDirty,
  saveAttemptKey,
  type ActiveDraftSnapshot,
  type DraftStamp,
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
    eq(gate.intent?.intentId, 2, "gate: newest intention is the only live one");
    const flight2 = deferred<void>();
    const flow2 = saveFlow(gate, flight2);
    flight2.resolve();
    eq((await flow2)?.intentId, 2, "gate: newest intention resolves normally");
  }

  // Discard: claimed once, and not while a save owns resolution.
  {
    const gate = new PendingIntentGate<Intent>();
    gate.open({ intentId: 1, kind: "create", name: "c.rs" });
    eq(gate.claimDiscard()?.intentId, 1, "gate: discard claims the intention");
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

// ── code-leave flow (TASK-510): the AppShell trio on the same gate ───

type CodeLeaveIntent = { intentId: number; target: string | null };

/**
 * Mirrors useSceneHandlers.handleCodeSaveAndLeave /
 * handleCodeDiscardAndLeave claim-for-claim for the AppShell code
 * dialog: lazily offer the intention capturing the deferred
 * target, claim the single flight slot, await the deferred
 * save/discard, re-arm on failure, claim the continuation once.
 * Returns the target the leave would navigate to, or null.
 */
async function codeLeaveFlow(
  gate: PendingIntentGate<CodeLeaveIntent>,
  seq: { next: number },
  offeredTarget: string | null,
  flight: Deferred<void>,
): Promise<string | null> {
  if (gate.intent === null) {
    gate.open({ intentId: ++seq.next, target: offeredTarget });
  }
  const claimed = gate.beginSave();
  if (!claimed) return null;
  try {
    await flight.promise;
  } catch {
    gate.failSave(claimed.intentId);
    return null;
  }
  const intent = gate.claimSaveContinuation(claimed.intentId);
  return intent ? intent.target : null;
}

async function proofCodeLeaveFlow(): Promise<void> {
  // Save ok: the captured destination is claimed exactly once.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    check(gate.busy, "leave: save flight is busy (dialog shows wait)");
    flight.resolve();
    eq(await flow, "scene", "leave: save success claims the captured target");
    check(
      gate.claimSaveContinuation(1) === null,
      "leave: continuation cannot be claimed twice",
    );
    // A second attempt after settling finds no live intention to begin.
    check(
      gate.beginSave() === null,
      "leave: settled gate begins no further save",
    );
  }

  // Double attempt during the flight: one slot for save and discard.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    eq(
      await codeLeaveFlow(gate, seq, "scene", deferred<void>()),
      null,
      "leave: double save during flight claims nothing",
    );
    eq(
      await codeLeaveFlow(gate, seq, "scene", deferred<void>()),
      null,
      "leave: discard during save flight shares the slot and is refused",
    );
    flight.resolve();
    eq(await flow, "scene", "leave: the single flight still owns the leave");
  }

  // Cancel (mouse or Escape — same settle) during the save flight.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    gate.cancel();
    check(!gate.busy, "leave: cancel during flight clears busy");
    flight.resolve();
    eq(
      await flow,
      null,
      "leave: save landing after cancel runs no continuation",
    );
  }

  // Cancel during the discard flight blocks the leave too.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "play", flight);
    gate.cancel();
    flight.resolve();
    eq(
      await flow,
      null,
      "leave: discard landing after cancel runs no continuation",
    );
  }

  // Discard ok: claimed once with the captured target.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "play", flight);
    flight.resolve();
    eq(await flow, "play", "leave: discard success claims the captured target");
    check(
      gate.beginSave() === null && gate.intent === null,
      "leave: settled discard leaves no live intention to begin again",
    );
  }

  // Failed save re-arms the same intention and destination (TASK-469).
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    flight.reject(new Error("injected write failure"));
    eq(await flow, null, "leave: failed save claims no continuation");
    eq(
      gate.intent?.target,
      "scene",
      "leave: failed save keeps the destination for retry",
    );
    check(!gate.busy, "leave: failed save clears busy for retry");
    const retry = deferred<void>();
    const retryFlow = codeLeaveFlow(gate, seq, "scene", retry);
    retry.resolve();
    eq(
      await retryFlow,
      "scene",
      "leave: retry after failure reaches the same destination once",
    );
  }

  // Failed discard re-arms; a following cancel settles for good.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    flight.reject(new Error("injected discard failure"));
    eq(await flow, null, "leave: failed discard claims no continuation");
    eq(
      gate.intent?.intentId,
      1,
      "leave: failed discard keeps the intention live",
    );
    gate.cancel();
    check(
      gate.intent === null && gate.beginSave() === null,
      "leave: cancel after a failed flight settles for good",
    );
  }

  // Supersede: a newer offer during the flight kills the old claim.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    gate.open({ intentId: ++seq.next, target: "play" });
    flight.resolve();
    eq(
      await flow,
      null,
      "leave: superseded flight completion claims no continuation",
    );
    const flight2 = deferred<void>();
    const flow2 = codeLeaveFlow(gate, seq, "play", flight2);
    flight2.resolve();
    eq(
      await flow2,
      "play",
      "leave: newest intention resolves to its own destination",
    );
  }

  // Late failure after cancel must not resurrect the leave.
  {
    const gate = new PendingIntentGate<CodeLeaveIntent>();
    const seq = { next: 0 };
    const flight = deferred<void>();
    const flow = codeLeaveFlow(gate, seq, "scene", flight);
    gate.cancel();
    flight.reject(new Error("late write failure"));
    eq(await flow, null, "leave: late failure after cancel claims nothing");
    check(
      gate.intent === null,
      "leave: late failure after cancel does not resurrect the intention",
    );
  }
}

// ── unified active draft (TASK-518) ─────────────────────────────────
//
// DraftSim mirrors useCodeFiles' TASK-518 wiring claim-for-claim
// (snapshot capture, publish rules, one mutation tail, tombstone,
// delete-apply check) against in-memory storage, so the orderings
// are proven with deferred promises over the REAL deciders above.

const tick = (): Promise<void> =>
  new Promise<void>((resolve) => setTimeout(resolve, 0));

async function rejects(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise;
    return null;
  } catch (e) {
    return e;
  }
}

class DraftSim {
  snap: ActiveDraftSnapshot = {
    fileId: "a.rs",
    draftId: 7,
    revision: 2,
    content: "alpha",
    lastSavedContent: "alpha0",
  };
  error: string | null = null;
  intentSeq = 0;
  storage = new Map<string, string>([["a.rs", "alpha0"]]);
  deletedDraftIds = new Set<number>();
  tail: Promise<void> = Promise.resolve();

  snapshot(): ActiveDraftSnapshot {
    return { ...this.snap };
  }
  edit(text: string): void {
    if (text !== this.snap.content) {
      this.snap = {
        ...this.snap,
        revision: this.snap.revision + 1,
        content: text,
      };
    }
  }
  switchTo(fileId: string, text: string): void {
    this.snap = {
      fileId,
      draftId: this.snap.draftId + 1,
      revision: 0,
      content: text,
      lastSavedContent: text,
    };
  }
  publishDiagnostic(issued: DraftStamp, message: string): void {
    if (decideDiagnosticPublish(issued, this.snapshot()) === "publish") {
      this.error = message;
    }
  }
  publishDraftDiagnostic(draftId: number, message: string): void {
    if (
      decideDraftDiagnosticPublish(draftId, this.snap.draftId) === "publish"
    ) {
      this.error = message;
    }
  }
  dirty(): boolean {
    return isDraftDirty(this.snapshot());
  }

  /** Mirrors the hook save attempt (capture -> tail -> confirm). */
  saveRun(write: Deferred<void>): Promise<void> {
    const snap = this.snapshot();
    const id = snap.fileId as string;
    const issued: DraftStamp = {
      draftId: snap.draftId,
      revision: snap.revision,
    };
    const text = snap.content;
    const attempt = async (): Promise<void> => {
      if (
        decideSaveWriteAfterDelete({
          draftId: issued.draftId,
          deletedDraftIds: this.deletedDraftIds,
        }) === "skip-deleted"
      ) {
        const message = "removed before save";
        this.publishDraftDiagnostic(issued.draftId, message);
        throw new Error(message);
      }
      try {
        await write.promise;
      } catch (e) {
        const message = e instanceof Error ? e.message : String(e);
        this.publishDiagnostic(issued, message);
        throw new Error(message);
      }
      this.storage.set(id, text);
      if (this.snap.fileId !== id || this.snap.draftId !== issued.draftId) {
        throw new Error("changed during save");
      }
      this.snap = { ...this.snap, lastSavedContent: text };
      if (this.snap.content !== text) {
        const message = "document changed during save";
        this.publishDraftDiagnostic(issued.draftId, message);
        throw new Error(message);
      }
      this.error = null;
    };
    const promise = this.tail.catch(() => undefined).then(attempt);
    this.tail = promise;
    return promise;
  }

  /** Mirrors the hook delete (intent -> tail -> apply check). */
  deleteRun(id: string, flight: Deferred<void>): Promise<void> {
    const issuedIntentId = ++this.intentSeq;
    const issuedSnap = this.snapshot();
    const operation = async (): Promise<void> => {
      if (id === issuedSnap.fileId) {
        this.deletedDraftIds.add(issuedSnap.draftId);
      }
      await flight.promise;
      this.storage.delete(id);
      const apply = decideDeleteApply(issuedIntentId, this.intentSeq);
      if (apply === "apply" && id === this.snap.fileId) {
        this.snap = {
          fileId: null,
          draftId: this.snap.draftId + 1,
          revision: 0,
          content: "",
          lastSavedContent: "",
        };
      }
      await tick();
      if (apply === "apply") this.error = null;
    };
    const promise = this.tail.catch(() => undefined).then(operation);
    this.tail = promise;
    return promise.catch((e: unknown) => {
      if (issuedIntentId === this.intentSeq) {
        this.publishDiagnostic(
          issuedSnap,
          e instanceof Error ? e.message : String(e),
        );
      }
    });
  }
}

function proofDiagnosticDeciders(): void {
  const issued: DraftStamp = { draftId: 7, revision: 2 };
  eq(
    decideDiagnosticPublish(issued, { draftId: 7, revision: 2 }),
    "publish",
    "518 diag: exact live draft revision publishes",
  );
  eq(
    decideDiagnosticPublish(issued, { draftId: 8, revision: 2 }),
    "drop",
    "518 diag: diagnostic of a previous file (draft changed) drops",
  );
  eq(
    decideDiagnosticPublish(issued, { draftId: 7, revision: 3 }),
    "drop",
    "518 diag: edit during flight (revision moved) drops exact diagnostic",
  );
  eq(
    decideDraftDiagnosticPublish(7, 7),
    "publish",
    "518 diag: changed-during-save verdict publishes for the live draft",
  );
  eq(
    decideDraftDiagnosticPublish(7, 8),
    "drop",
    "518 diag: draft verdict drops once another draft is active",
  );
  eq(decideDeleteApply(5, 5), "apply", "518 delete: latest intention applies");
  eq(
    decideDeleteApply(5, 6),
    "drop-superseded",
    "518 delete: superseded delete landing drops (no reset, no clear)",
  );
  eq(
    decideSaveWriteAfterDelete({ draftId: 7, deletedDraftIds: new Set([7]) }),
    "skip-deleted",
    "518 order: save of a tombstoned draft skips the write",
  );
  eq(
    decideSaveWriteAfterDelete({ draftId: 8, deletedDraftIds: new Set([7]) }),
    "write",
    "518 order: a later draft of the same file is not tombstoned",
  );
}

function proofOpenRequestPolicy(): void {
  eq(
    decideOpenRequest({
      requestedId: "a.rs",
      activeId: "a.rs",
      dirty: false,
      force: false,
    }),
    "keep-active",
    "518 policy: re-click active file keeps it (clean)",
  );
  eq(
    decideOpenRequest({
      requestedId: "a.rs",
      activeId: "a.rs",
      dirty: true,
      force: false,
    }),
    "keep-active",
    "518 policy: re-click active file keeps the dirty draft, no refusal",
  );
  eq(
    decideOpenRequest({
      requestedId: "a.rs",
      activeId: "a.rs",
      dirty: true,
      force: true,
    }),
    "issue",
    "518 policy: forced reload of the active file issues a read",
  );
  eq(
    decideOpenRequest({
      requestedId: "b.rs",
      activeId: "a.rs",
      dirty: true,
      force: false,
    }),
    "refuse-dirty",
    "518 policy: different file over dirty draft refused (TASK-470)",
  );
  eq(
    decideOpenRequest({
      requestedId: "b.rs",
      activeId: "a.rs",
      dirty: false,
      force: false,
    }),
    "issue",
    "518 policy: different file over clean draft issues",
  );
  eq(
    decideOpenRequest({
      requestedId: "b.rs",
      activeId: null,
      dirty: false,
      force: false,
    }),
    "issue",
    "518 policy: first open with nothing active issues",
  );
}

async function proofDraftDiagnosticsAndDirty(): Promise<void> {
  // Same-tick capture (AC1): render text lags the live draft; the
  // save must write and confirm the LIVE snapshot text.
  {
    const sim = new DraftSim();
    sim.edit("edited-same-tick");
    const renderText = "alpha"; // stale render closure value
    check(
      sim.snapshot().content !== renderText,
      "518 AC1: setup — live draft text differs from stale render text",
    );
    const write = deferred<void>();
    const save = sim.saveRun(write);
    write.resolve();
    await save;
    eq(
      sim.storage.get("a.rs"),
      "edited-same-tick",
      "518 AC1: save wrote the live snapshot text, not the render text",
    );
    check(!sim.dirty(), "518 AC1: confirmed snapshot leaves the draft clean");
  }

  // Edit during write: storage gets the snapshot, the later text
  // stays dirty against it, and the verdict diagnostic publishes.
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const write = deferred<void>();
    const outcome = rejects(sim.saveRun(write));
    sim.edit("v3-later");
    write.resolve();
    const cause = await outcome;
    check(
      cause instanceof Error && cause.message.includes("changed during save"),
      "518 AC1: edit during write rejects with the changed-during-save cause",
    );
    eq(
      sim.storage.get("a.rs"),
      "v2",
      "518 AC1: storage holds exactly the written snapshot",
    );
    check(
      sim.dirty(),
      "518 AC1: later draft stays dirty against the written text",
    );
    eq(
      sim.error,
      "document changed during save",
      "518 diag: changed-during-save verdict published for the live draft",
    );
    // Returning to the written text leaves nothing unsaved.
    sim.edit("v2");
    check(!sim.dirty(), "518 dirty: returning to written text is clean");
  }

  // Late write failure live draft: publishes (TASK-469 visible cause).
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const write = deferred<void>();
    const outcome = rejects(sim.saveRun(write));
    write.reject(new Error("injected write failure"));
    await outcome;
    eq(
      sim.error,
      "injected write failure",
      "518 diag: write failure on the live revision publishes",
    );
    check(sim.dirty(), "518 dirty: failed save keeps the draft dirty");
  }

  // Late write failure after switching files: dropped whole; the
  // new draft's diagnostic slot is untouched (parent residual a).
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const write = deferred<void>();
    const outcome = rejects(sim.saveRun(write));
    sim.switchTo("b.rs", "bravo");
    sim.error = "B diagnostic";
    write.reject(new Error("write failed for a.rs"));
    const cause = await outcome;
    check(
      cause instanceof Error && cause.message === "write failed for a.rs",
      "518 diag: stale save still rejects for its own caller",
    );
    eq(
      sim.error,
      "B diagnostic",
      "518 diag: late a.rs failure does not publish over b.rs",
    );
    check(
      !sim.dirty(),
      "518 dirty: b.rs snapshot derives clean from its own identity",
    );
  }

  // Save confirms, then edit, then switch: dirty always derives
  // from the snapshot of the draft that is active now.
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const write = deferred<void>();
    const save = sim.saveRun(write);
    write.resolve();
    await save;
    check(!sim.dirty(), "518 dirty: clean right after confirmed save");
    sim.edit("v3");
    check(sim.dirty(), "518 dirty: post-save edit is dirty again");
    sim.switchTo("b.rs", "bravo");
    check(!sim.dirty(), "518 dirty: new draft starts from its own saved text");
    sim.edit("bravo2");
    check(sim.dirty(), "518 dirty: edit on the new draft is dirty");
  }
}

async function proofDeleteLandingAndOrder(): Promise<void> {
  // Late delete success after a newer open: no reset, no clear (AC2).
  {
    const sim = new DraftSim();
    const flight = deferred<void>();
    const del = sim.deleteRun("a.rs", flight);
    await tick(); // delete operation is in flight on the tail
    sim.intentSeq++; // newer open intention (b.rs)
    sim.switchTo("b.rs", "bravo");
    sim.error = "open B diagnostic";
    flight.resolve();
    await del;
    eq(
      sim.error,
      "open B diagnostic",
      "518 AC2: late delete success does not clear the newer diagnostic",
    );
    eq(
      sim.snap.fileId,
      "b.rs",
      "518 AC2: late delete does not reset the newer document",
    );
    eq(
      sim.snap.content,
      "bravo",
      "518 AC2: newer draft text intact after late delete",
    );
    check(
      !sim.storage.has("a.rs"),
      "518 AC2: the delete itself still removed a.rs from storage",
    );
  }

  // Late delete after the SAME id was reopened: the fresh draft
  // must survive (its draft id differs from the tombstoned one).
  {
    const sim = new DraftSim();
    const flight = deferred<void>();
    const del = sim.deleteRun("a.rs", flight);
    await tick();
    sim.intentSeq++; // forced reopen of a.rs
    sim.switchTo("a.rs", "fresh reopen");
    flight.resolve();
    await del;
    eq(
      sim.snap.content,
      "fresh reopen",
      "518 AC2: late delete landing after reopening the same id keeps the fresh draft",
    );
  }

  // Latest delete of the active file: applies (reset + clear).
  {
    const sim = new DraftSim();
    sim.error = "stale cause";
    const flight = deferred<void>();
    const del = sim.deleteRun("a.rs", flight);
    await tick();
    flight.resolve();
    await del;
    eq(
      sim.snap.fileId,
      null,
      "518 delete: latest delete resets the active file",
    );
    eq(sim.error, null, "518 delete: latest delete clears the operation error");
    check(!sim.dirty(), "518 delete: reset draft is clean");
  }

  // Save issued FIRST, delete second: order is explicit — the
  // write lands, then the file is removed; nothing recreates it.
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const write = deferred<void>();
    const save = sim.saveRun(write);
    const delFlight = deferred<void>();
    const del = sim.deleteRun("a.rs", delFlight);
    await tick();
    write.resolve();
    await save;
    eq(
      sim.storage.get("a.rs"),
      "v2",
      "518 AC2: save-before-delete landed its write first (explicit order)",
    );
    delFlight.resolve();
    await del;
    check(
      !sim.storage.has("a.rs"),
      "518 AC2: delete after save removes the file; no recreation",
    );
  }

  // Save issued AFTER the delete: queued behind it on the tail,
  // tombstone check skips the write — the file stays deleted.
  {
    const sim = new DraftSim();
    sim.edit("v2");
    const delFlight = deferred<void>();
    const del = sim.deleteRun("a.rs", delFlight);
    const write = deferred<void>();
    const outcome = rejects(sim.saveRun(write));
    await tick(); // delete op in flight; save attempt queued behind
    delFlight.resolve();
    await del;
    write.resolve();
    const cause = await outcome;
    check(
      cause instanceof Error && cause.message.includes("removed before save"),
      "518 AC2: save queued behind delete rejects as removed, writes nothing",
    );
    check(
      !sim.storage.has("a.rs"),
      "518 AC2: delete-then-save does not recreate the file",
    );
    eq(
      sim.snap.fileId,
      null,
      "518 AC2: active document was reset by the delete, save did not resurrect it",
    );
  }
}

async function proofStayPolicyDeferred(): Promise<void> {
  // Click A while B's open is in flight: keep-active takes the
  // next intention; B's late reply is drop-superseded and A's
  // draft + diagnostic stay untouched (AC3).
  const sim = new DraftSim();
  sim.intentSeq = 3;
  const issuedB: IssuanceSnapshot = {
    intentId: 3,
    draftId: sim.snap.draftId,
    revision: sim.snap.revision,
    content: sim.snap.content,
  };
  const reply = deferred<string>();
  sim.error = "A diagnostic";
  // User re-clicks A: hook keep-active path takes intent 4.
  eq(
    decideOpenRequest({
      requestedId: "a.rs",
      activeId: sim.snap.fileId,
      dirty: sim.dirty(),
      force: false,
    }),
    "keep-active",
    "518 AC3: re-clicking A while B opens classifies keep-active",
  );
  sim.intentSeq++;
  reply.resolve("bravo");
  const payload = await reply.promise;
  check(payload === "bravo", "518 AC3: B reply arrived late");
  const live: IssuanceSnapshot = {
    intentId: sim.intentSeq,
    draftId: sim.snap.draftId,
    revision: sim.snap.revision,
    content: sim.snap.content,
  };
  eq(
    decideOpenApply(issuedB, live),
    "drop-superseded",
    "518 AC3: late B reply dropped after the stay intention",
  );
  eq(
    sim.error,
    "A diagnostic",
    "518 AC3: dropped B reply touches no diagnostic",
  );
  eq(
    sim.snap.content,
    "alpha",
    "518 AC3: A draft text untouched by the stay policy",
  );
}

// ── TASK-781: save conflict + return-session restore ─────────────────

function proofSaveConflictAndReturn(): void {
  // Normal save: storage still holds the last-saved text.
  eq(
    decideSaveConflict({
      storedContent: "saved",
      lastSavedContent: "saved",
      snapshot: "draft",
    }),
    "proceed",
    "781 conflict: untouched storage proceeds",
  );
  // External writer landed exactly the snapshot being saved.
  eq(
    decideSaveConflict({
      storedContent: "draft",
      lastSavedContent: "saved",
      snapshot: "draft",
    }),
    "proceed",
    "781 conflict: storage already at the snapshot proceeds",
  );
  // External writer moved the file underneath the draft.
  eq(
    decideSaveConflict({
      storedContent: "external",
      lastSavedContent: "saved",
      snapshot: "draft",
    }),
    "conflict",
    "781 conflict: storage moved away from both refuses",
  );
  // Clean repeat save (snapshot == last-saved) still proceeds
  // when storage matches; a moved file conflicts even clean.
  eq(
    decideSaveConflict({
      storedContent: "external",
      lastSavedContent: "saved",
      snapshot: "saved",
    }),
    "conflict",
    "781 conflict: clean save over moved storage refuses",
  );

  // Return restore: remembered file into an empty editor.
  eq(
    decideSessionRestore({
      sessionFileId: "a",
      navigationFileId: null,
      activeFileId: null,
    }),
    "restore",
    "781 restore: remembered file into empty editor restores",
  );
  eq(
    decideSessionRestore({
      sessionFileId: null,
      navigationFileId: null,
      activeFileId: null,
    }),
    "skip",
    "781 restore: no session (first ever mount) skips",
  );
  eq(
    decideSessionRestore({
      sessionFileId: "a",
      navigationFileId: null,
      activeFileId: "b",
    }),
    "skip",
    "781 restore: a file already active skips",
  );
  eq(
    decideSessionRestore({
      sessionFileId: "a",
      navigationFileId: "b",
      activeFileId: null,
    }),
    "skip",
    "781 restore: jump-to-source for another file keeps ownership",
  );
  eq(
    decideSessionRestore({
      sessionFileId: "a",
      navigationFileId: "a",
      activeFileId: null,
    }),
    "restore",
    "781 restore: jump-to-source for the same file restores",
  );

  // Cursor offsets clamp into the reopened document.
  eq(
    clampSelectionOffsets(3, 9, 20),
    { anchor: 3, head: 9 },
    "781 clamp: in-range offsets unchanged",
  );
  eq(
    clampSelectionOffsets(30, 25, 20),
    { anchor: 20, head: 20 },
    "781 clamp: offsets past a shrunk document clamp to its end",
  );
  eq(
    clampSelectionOffsets(-4, 0, 20),
    { anchor: 0, head: 0 },
    "781 clamp: negative offsets clamp to the start",
  );
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofOpenApply();
  proofSaveKey();
  proofCreateAutoOpen();
  await proofGate();
  await proofCodeLeaveFlow();
  proofDiagnosticDeciders();
  proofOpenRequestPolicy();
  await proofDraftDiagnosticsAndDirty();
  await proofDeleteLandingAndOrder();
  await proofStayPolicyDeferred();
  proofSaveConflictAndReturn();
  console.log(`CODE-FILE-INTENT NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
