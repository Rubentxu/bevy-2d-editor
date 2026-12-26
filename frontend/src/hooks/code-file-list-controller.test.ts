/**
 * Headless node proof for the source-file list + polling lifecycle
 * (TASK-471, R9-C). Compiled and run by the shared TASK-403 Node
 * runner (`node tools/pipeline-inventory/node-proofs.mjs`), same
 * harness as `scene-assets-controller.test.ts`.
 *
 * Why this layer: `useCodeFiles` is a React hook and this repo has
 * no hook-rendering harness (no vitest). The refresh/poll logic the
 * hook used to inline now lives in `CodeFileListController` — the
 * exact object the hook wires via `useSyncExternalStore` — so the
 * timing guarantees are proven here against the real code, with
 * the GUI spec covering only the visible banner/list behaviour.
 *
 * Clock: the controller receives injected timers, so this proof
 * drives a fake clock and counts pending timers and fetchList
 * queries exactly. Reads are manually settled deferred promises,
 * which is what makes "hide/unmount during the read" and
 * "invalidate during a flight" reproducible.
 *
 * Scenarios (AC #1/#2/#3):
 * - a valid empty list (resolved `[]`, no error) is distinct from a
 *   rejection whose message contains "source": the failure keeps
 *   the last known list, records the cause verbatim, and the next
 *   success recovers both list and slot
 * - hiding or unmounting during a read (or with a poll timer
 *   pending) leaves zero timers and drops the result on settle;
 *   coming back starts exactly one new read; a still-pending
 *   abandoned flight is never overlapped (max one query at a time)
 * - `refreshNow()` (the create/delete path) during a flight starts
 *   no concurrent query, keeps exactly one trailing invalidation,
 *   and resolves only after that trailing read; while idle it
 *   reads immediately without duplicating the pending poll timer
 * - identical outcomes publish no new snapshot (TASK-340 guard)
 */

import type { SourceFile } from "../services/code-files";
import { CodeFileListController } from "./code-file-list-controller";

// ── tiny assertion helpers (same pattern as scene-assets proof) ───────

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

// ── fake clock: the only timers the controller can schedule ───────────

class FakeClock {
  private timers = new Map<number, { fn: () => void; at: number }>();
  private nextId = 1;
  private now = 0;

  setTimeout = (fn: () => void, ms: number): unknown => {
    const id = this.nextId++;
    this.timers.set(id, { fn, at: this.now + ms });
    return id;
  };

  clearTimeout = (id: unknown): void => {
    this.timers.delete(id as number);
  };

  tick(ms: number): void {
    const target = this.now + ms;
    for (;;) {
      let dueId = -1;
      let dueAt = Number.POSITIVE_INFINITY;
      for (const [id, t] of this.timers) {
        if (t.at <= target && t.at < dueAt) {
          dueId = id;
          dueAt = t.at;
        }
      }
      if (dueId < 0) break;
      const due = this.timers.get(dueId)!;
      this.timers.delete(dueId);
      this.now = due.at;
      due.fn();
    }
    this.now = target;
  }

  get pending(): number {
    return this.timers.size;
  }
}

// ── deferred fetch stub with concurrency tracking ─────────────────────

interface PendingRead {
  resolve: (list: SourceFile[]) => void;
  reject: (e: unknown) => void;
}

class FetchStub {
  calls = 0;
  active = 0;
  maxActive = 0;
  private pending: PendingRead[] = [];

  fetchList = (): Promise<SourceFile[]> => {
    this.calls += 1;
    this.active += 1;
    this.maxActive = Math.max(this.maxActive, this.active);
    return new Promise<SourceFile[]>((resolve, reject) => {
      this.pending.push({ resolve, reject });
    });
  };

  resolveLast(list: SourceFile[]): void {
    const read = this.pending.pop();
    if (!read) throw new Error("no pending read to resolve");
    this.active -= 1;
    read.resolve(list);
  }

  rejectLast(e: unknown): void {
    const read = this.pending.pop();
    if (!read) throw new Error("no pending read to reject");
    this.active -= 1;
    read.reject(e);
  }
}

const f = (name: string): SourceFile => ({
  id: name,
  path: name,
  name,
});

/** Flush the microtask chain (controller settles are microtasks). */
async function flush(): Promise<void> {
  for (let i = 0; i < 6; i += 1) await Promise.resolve();
}

function makeSut(): {
  clock: FakeClock;
  stub: FetchStub;
  controller: CodeFileListController;
} {
  const clock = new FakeClock();
  const stub = new FetchStub();
  const controller = new CodeFileListController({
    fetchList: stub.fetchList,
    setTimeout: clock.setTimeout,
    clearTimeout: clock.clearTimeout,
  });
  return { clock, stub, controller };
}

// ── AC1: valid empty vs failure (incl. "source" in the message) ───────

async function proofEmptyVersusFailure(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  eq(stub.calls, 1, "start launches exactly one read");
  eq(clock.pending, 0, "no timer while the first read is in flight");

  stub.resolveLast([]);
  await flush();
  eq(controller.getSnapshot().files, [], "valid empty list publishes []");
  eq(controller.getSnapshot().listError, null, "valid empty list has no error");
  eq(clock.pending, 1, "one poll timer scheduled after settle");

  clock.tick(4999);
  eq(stub.calls, 1, "empty known list polls slow (5s): nothing at 4999ms");
  clock.tick(1);
  eq(stub.calls, 2, "slow poll fires at 5000ms");

  stub.rejectLast(new Error("sources/ directory unavailable TASK471"));
  await flush();
  eq(
    controller.getSnapshot().listError,
    "sources/ directory unavailable TASK471",
    "failure with 'source' in the message is recorded verbatim, not treated as empty",
  );
  eq(
    controller.getSnapshot().files,
    [],
    "known list kept (still the valid empty)",
  );
  eq(clock.pending, 1, "poll chain survives a failure with one timer");

  clock.tick(5000);
  eq(stub.calls, 3, "recovery poll fires (slow cadence while list empty)");
  stub.resolveLast([f("a.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("a.rs")],
    "recovery publishes the fresh list",
  );
  eq(
    controller.getSnapshot().listError,
    null,
    "recovery clears the list error",
  );

  clock.tick(999);
  eq(stub.calls, 3, "non-empty known list polls fast (1s): nothing at 999ms");
  clock.tick(1);
  eq(stub.calls, 4, "fast poll fires at 1000ms");

  stub.rejectLast(new Error("source backend exploded TASK471"));
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("a.rs")],
    "failure keeps the last known non-empty list (no fake empty folder)",
  );
  eq(
    controller.getSnapshot().listError,
    "source backend exploded TASK471",
    "failure cause shown alongside the kept list",
  );

  clock.tick(1000);
  eq(stub.calls, 5, "next poll after failure (fast cadence from kept list)");
  stub.resolveLast([f("a.rs"), f("b.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("a.rs"), f("b.rs")],
    "post-failure success updates the list",
  );
  eq(
    controller.getSnapshot().listError,
    null,
    "post-failure success clears the slot",
  );

  controller.stop();
  eq(clock.pending, 0, "stop leaves zero timers");
  clock.tick(60_000);
  eq(stub.calls, 5, "no queries after stop");
  eq(stub.maxActive, 1, "never more than one query in flight");
}

// ── AC2: hide/unmount during a read leaves zero timers ────────────────

async function proofHideAndUnmountDuringRead(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  eq(stub.calls, 1, "start launches the first read");

  controller.setVisible(false);
  eq(clock.pending, 0, "hide during the read: zero timers");
  stub.resolveLast([f("x.rs")]);
  await flush();
  eq(controller.getSnapshot().files, [], "hidden settle publishes nothing");
  eq(clock.pending, 0, "hidden settle reschedules nothing (zero timers)");
  clock.tick(60_000);
  eq(stub.calls, 1, "no queries while hidden");

  controller.setVisible(true);
  eq(stub.calls, 2, "coming back starts exactly one new read");
  controller.setVisible(true);
  controller.start();
  eq(stub.calls, 2, "repeated show/start starts no extra read");

  stub.resolveLast([f("x.rs")]);
  await flush();
  eq(controller.getSnapshot().files, [f("x.rs")], "return read publishes");
  eq(clock.pending, 1, "one poll timer after the return read");

  controller.setVisible(false);
  eq(clock.pending, 0, "hide with a pending poll timer: zero timers");
  clock.tick(60_000);
  eq(stub.calls, 2, "pending poll does not fire while hidden");

  controller.setVisible(true);
  eq(stub.calls, 3, "second return starts exactly one read");
  stub.resolveLast([f("x.rs")]);
  await flush();

  clock.tick(1000);
  eq(stub.calls, 4, "poll resumes the single chain");
  controller.stop();
  eq(clock.pending, 0, "unmount during the read: zero timers");
  stub.resolveLast([f("y.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("x.rs")],
    "settle after unmount publishes nothing",
  );
  eq(clock.pending, 0, "settle after unmount schedules nothing");
  clock.tick(60_000);
  eq(stub.calls, 4, "the unmounted chain never queries again");

  controller.start();
  eq(stub.calls, 5, "remount starts exactly one read");
  stub.resolveLast([f("y.rs")]);
  await flush();
  eq(controller.getSnapshot().files, [f("y.rs")], "remount read publishes");
  eq(clock.pending, 1, "one timer after remount settle");
  controller.stop();
  eq(stub.maxActive, 1, "never more than one query in flight");
}

async function proofReturnWhileAbandonedFlightPending(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  eq(stub.calls, 1, "first read in flight");

  controller.setVisible(false);
  controller.setVisible(true);
  eq(
    stub.calls,
    1,
    "return while the abandoned flight is still pending starts no concurrent query",
  );

  stub.resolveLast([f("stale.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [],
    "abandoned result dropped, not published",
  );
  eq(stub.calls, 2, "exactly one trailing read follows the dropped flight");

  stub.resolveLast([f("fresh.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("fresh.rs")],
    "trailing read publishes",
  );
  eq(clock.pending, 1, "single poll timer after the trailing read");
  eq(stub.maxActive, 1, "queries never overlapped");
  controller.stop();
}

async function proofHiddenAtMount(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.setVisible(false);
  controller.start();
  eq(stub.calls, 0, "hidden at mount: no read started");
  eq(clock.pending, 0, "hidden at mount: zero timers");
  clock.tick(60_000);
  eq(stub.calls, 0, "still no reads while hidden");
  controller.setVisible(true);
  eq(stub.calls, 1, "first show starts exactly one read");
  stub.resolveLast([]);
  await flush();
  eq(
    controller.getSnapshot().listError,
    null,
    "valid empty after hidden mount",
  );
  controller.stop();
}

// ── AC3: immediate invalidation coalesced with an in-flight read ──────

async function proofRefreshNowCoalescing(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  eq(stub.calls, 1, "poll read in flight");

  let resolved1 = false;
  let resolved2 = false;
  const p1 = controller.refreshNow().then(() => {
    resolved1 = true;
  });
  const p2 = controller.refreshNow().then(() => {
    resolved2 = true;
  });
  eq(
    stub.calls,
    1,
    "create/delete refresh during a flight starts no concurrent query",
  );

  stub.resolveLast([]);
  await flush();
  eq(stub.calls, 2, "exactly one trailing read follows the flight");
  check(
    !resolved1 && !resolved2,
    "refreshNow promises wait for the trailing read",
  );
  eq(
    controller.getSnapshot().files,
    [],
    "stale flight result published meanwhile",
  );
  eq(clock.pending, 0, "no timer while the trailing read is in flight");

  stub.resolveLast([f("created.rs")]);
  await flush();
  await Promise.all([p1, p2]);
  check(
    resolved1 && resolved2,
    "both refreshNow promises resolve after the trailing read",
  );
  eq(
    controller.getSnapshot().files,
    [f("created.rs")],
    "trailing read reflects the create (last invalidation kept)",
  );
  eq(clock.pending, 1, "exactly one poll timer after the coalesced reads");

  const p3 = controller.refreshNow();
  eq(stub.calls, 3, "idle refreshNow reads immediately");
  eq(clock.pending, 1, "pending poll timer untouched by the immediate read");
  stub.resolveLast([f("created.rs")]);
  await flush();
  await p3;
  eq(clock.pending, 1, "still exactly one timer (no duplicate chain)");

  clock.tick(1000);
  eq(stub.calls, 4, "the pending poll fires exactly once");
  stub.resolveLast([f("created.rs")]);
  await flush();
  eq(clock.pending, 1, "chain continues with one timer");
  eq(stub.maxActive, 1, "queries never overlapped");
  controller.stop();
}

async function proofRefreshNowWaiterReleasedOnStop(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  let resolved = false;
  const p = controller.refreshNow().then(() => {
    resolved = true;
  });
  controller.stop();
  await flush();
  await p;
  check(resolved, "stop releases a pending refreshNow waiter (no hang)");
  eq(clock.pending, 0, "zero timers after stop");
  stub.resolveLast([f("late.rs")]);
  await flush();
  eq(
    controller.getSnapshot().files,
    [],
    "late settle after stop publishes nothing",
  );
  eq(clock.pending, 0, "late settle schedules nothing");
}

// ── identical outcomes publish nothing; raw rejection shapes ──────────

async function proofIdenticalOutcomesDoNotPublish(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  let publishes = 0;
  controller.subscribe(() => {
    publishes += 1;
  });
  controller.start();

  stub.resolveLast([f("a.rs")]);
  await flush();
  eq(publishes, 1, "first list publishes once");
  const snap1 = controller.getSnapshot();

  clock.tick(1000);
  stub.resolveLast([f("a.rs")]);
  await flush();
  eq(publishes, 1, "identical list publishes nothing extra");
  check(
    controller.getSnapshot() === snap1,
    "snapshot reference kept on identical list",
  );

  clock.tick(1000);
  stub.rejectLast(new Error("source boom TASK471"));
  await flush();
  eq(publishes, 2, "failure publishes the error slot once");
  check(
    controller.getSnapshot().files === snap1.files,
    "failure keeps the same files reference",
  );

  clock.tick(1000);
  stub.rejectLast(new Error("source boom TASK471"));
  await flush();
  eq(publishes, 2, "identical failure publishes nothing extra");

  clock.tick(1000);
  stub.resolveLast([f("a.rs")]);
  await flush();
  eq(publishes, 3, "recovery publishes once (error cleared)");
  check(
    controller.getSnapshot().files === snap1.files,
    "identical recovery keeps the files reference",
  );
  controller.stop();
}

async function proofNonErrorRejections(): Promise<void> {
  const { clock, stub, controller } = makeSut();
  controller.start();
  stub.resolveLast([f("a.rs")]);
  await flush();

  clock.tick(1000);
  stub.rejectLast({});
  await flush();
  eq(
    controller.getSnapshot().files,
    [f("a.rs")],
    "plain-object rejection keeps the known list (not an empty folder)",
  );
  check(
    controller.getSnapshot().listError !== null,
    "plain-object rejection still records an error",
  );

  clock.tick(1000);
  stub.rejectLast("");
  await flush();
  eq(
    controller.getSnapshot().listError,
    "useCodeFiles: refresh failed",
    "empty rejection falls back to a named failure, not silence",
  );
  controller.stop();
}

// ── runner ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofEmptyVersusFailure();
  await proofHideAndUnmountDuringRead();
  await proofReturnWhileAbandonedFlightPending();
  await proofHiddenAtMount();
  await proofRefreshNowCoalescing();
  await proofRefreshNowWaiterReleasedOnStop();
  await proofIdenticalOutcomesDoNotPublish();
  await proofNonErrorRejections();
  console.log(
    `CODE-FILE-LIST-CONTROLLER NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
