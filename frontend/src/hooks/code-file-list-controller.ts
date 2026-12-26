import type { SourceFile } from "../services/code-files";

/**
 * Source-file list + polling lifecycle for `useCodeFiles` (TASK-471).
 *
 * Consumes the service's normalized shape only: `fetchList` resolves
 * with a `SourceFile[]` (empty when the sources/ folder is genuinely
 * empty) and throws on failure. The outcome of a read is structural —
 * resolved vs rejected — never inferred from the error text: the old
 * hook matching substrings like "source" treated real failures as an
 * empty folder and wiped the known list.
 *
 * On failure the last good list is kept and `listError` carries the
 * cause verbatim; the next successful read clears only that slot and
 * publishes the fresh list (recovery through the poll). A valid empty
 * list publishes `files: []` with `listError: null`, which is how the
 * two states stay distinguishable.
 *
 * Polling state machine (single chain, at most one physical read and
 * at most one timer at any moment):
 * - a read settles -> publish (if still current) -> schedule the
 *   next poll (1 s, or 5 s while the known list is empty);
 * - `refreshNow()` during a flight does not start a concurrent query:
 *   it records the invalidation and resolves after exactly one
 *   trailing read (create/delete stay immediate without overlap);
 * - hiding or stopping bumps the generation, clears the timer and
 *   drops the in-flight result, so a settle-after-hide/unmount can
 *   neither publish nor reschedule — zero timers while away. Coming
 *   back starts one read; if the abandoned flight is still physically
 *   pending it is awaited (dropped) and the trailing read follows, so
 *   queries never run simultaneously.
 *
 * Timers are injected so tests drive a fake clock and count pending
 * timers and queries exactly (the React hook has no test harness in
 * this repo; this controller is the exact logic it wires).
 */

export interface CodeFileListDeps {
  /** Service read, already normalized to `SourceFile[]`; throws on failure. */
  fetchList: () => Promise<SourceFile[]>;
  setTimeout?: (fn: () => void, ms: number) => unknown;
  clearTimeout?: (id: unknown) => void;
  fastIntervalMs?: number;
  slowIntervalMs?: number;
}

export interface CodeFileListSnapshot {
  files: SourceFile[];
  listError: string | null;
}

const DEFAULT_FAILURE_MESSAGE = "useCodeFiles: refresh failed";

function errorMessage(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  return message || DEFAULT_FAILURE_MESSAGE;
}

type ReadOutcome =
  { ok: true; list: SourceFile[] } | { ok: false; message: string };

interface Waiter {
  targetSeq: number;
  resolve: () => void;
}

export class CodeFileListController {
  private snapshot: CodeFileListSnapshot = { files: [], listError: null };
  private readonly listeners = new Set<() => void>();
  private readonly fetchList: () => Promise<SourceFile[]>;
  private readonly setTimer: (fn: () => void, ms: number) => unknown;
  private readonly clearTimerFn: (id: unknown) => void;
  private readonly fastIntervalMs: number;
  private readonly slowIntervalMs: number;

  private started = false;
  private visible = true;
  private generation = 0;
  private timer: unknown = null;
  private hasTimer = false;
  /** Seq of the physically running read; 0 when none. */
  private inFlightSeq = 0;
  private launchSeq = 0;
  private trailing = false;
  private waiters: Waiter[] = [];

  constructor(deps: CodeFileListDeps) {
    this.fetchList = deps.fetchList;
    this.setTimer = deps.setTimeout ?? ((fn, ms) => setTimeout(fn, ms));
    this.clearTimerFn =
      deps.clearTimeout ??
      ((id) => clearTimeout(id as ReturnType<typeof setTimeout>));
    this.fastIntervalMs = deps.fastIntervalMs ?? 1000;
    this.slowIntervalMs = deps.slowIntervalMs ?? 5000;
  }

  getSnapshot = (): CodeFileListSnapshot => this.snapshot;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private isRunning(): boolean {
    return this.started && this.visible;
  }

  /** Mount: start the single poll chain (one immediate read). */
  start(): void {
    if (this.started) return;
    this.started = true;
    if (this.visible) this.launchOrTrail();
  }

  /** Unmount: zero timers, in-flight results dropped, waiters released. */
  stop(): void {
    this.started = false;
    this.pause();
  }

  /** Visibility: hiding pauses exactly like unmount; showing resumes. */
  setVisible(visible: boolean): void {
    if (visible === this.visible) return;
    this.visible = visible;
    if (!visible) {
      this.pause();
    } else if (this.started) {
      this.launchOrTrail();
    }
  }

  /**
   * Immediate read for own create/delete. Never runs concurrently
   * with a flight: an in-flight read is followed by exactly one
   * trailing read, and the returned promise resolves once a read
   * launched at-or-after this call has settled.
   */
  refreshNow(): Promise<void> {
    return new Promise<void>((resolve) => {
      this.waiters.push({ targetSeq: this.launchSeq + 1, resolve });
      this.launchOrTrail();
    });
  }

  private pause(): void {
    this.generation += 1;
    this.clearPendingTimer();
    this.trailing = false;
    this.resolveWaiters(() => true);
  }

  private launchOrTrail(): void {
    if (this.inFlightSeq !== 0) {
      this.trailing = true;
      return;
    }
    const seq = ++this.launchSeq;
    this.inFlightSeq = seq;
    const generation = this.generation;
    void (async () => {
      let outcome: ReadOutcome;
      try {
        outcome = { ok: true, list: await this.fetchList() };
      } catch (e) {
        outcome = { ok: false, message: errorMessage(e) };
      }
      if (this.inFlightSeq === seq) this.inFlightSeq = 0;
      const running = this.isRunning();
      const publishable = running && generation === this.generation;
      if (publishable) this.publish(outcome);
      this.resolveWaiters((w) => w.targetSeq <= seq);
      if (this.trailing) {
        this.trailing = false;
        if (running) {
          this.launchOrTrail();
          return;
        }
      }
      if (publishable) this.scheduleNext();
    })();
  }

  private publish(outcome: ReadOutcome): void {
    const prev = this.snapshot;
    let next: CodeFileListSnapshot;
    if (outcome.ok) {
      // TASK-340 equality guard: an unchanged list keeps the
      // previous reference so degraded polls never re-render.
      const files =
        JSON.stringify(prev.files) === JSON.stringify(outcome.list)
          ? prev.files
          : outcome.list;
      next = { files, listError: null };
    } else {
      // Failure keeps the last good list; only the slot changes.
      next = { files: prev.files, listError: outcome.message };
    }
    if (next.files === prev.files && next.listError === prev.listError) {
      return;
    }
    this.snapshot = next;
    for (const listener of [...this.listeners]) listener();
  }

  private scheduleNext(): void {
    if (!this.isRunning() || this.hasTimer) return;
    const delay =
      this.snapshot.files.length === 0
        ? this.slowIntervalMs
        : this.fastIntervalMs;
    this.hasTimer = true;
    this.timer = this.setTimer(() => {
      this.hasTimer = false;
      this.timer = null;
      if (this.isRunning()) this.launchOrTrail();
    }, delay);
  }

  private clearPendingTimer(): void {
    if (!this.hasTimer) return;
    this.hasTimer = false;
    const timer = this.timer;
    this.timer = null;
    this.clearTimerFn(timer);
  }

  private resolveWaiters(match: (w: Waiter) => boolean): void {
    if (this.waiters.length === 0) return;
    const pending: Waiter[] = [];
    for (const waiter of this.waiters) {
      if (match(waiter)) waiter.resolve();
      else pending.push(waiter);
    }
    this.waiters = pending;
  }
}
