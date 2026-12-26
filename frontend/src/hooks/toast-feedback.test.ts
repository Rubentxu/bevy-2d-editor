/**
 * Headless node proof for the toast-feedback decisions
 * (TASK-550). Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`), same harness
 * as `code-file-intent.test.ts`.
 *
 * Why this layer: `ToastProvider` is React state; the collapse
 * rule it applies lives in `toast-feedback.ts`, so the window /
 * expiry / distinctness matrix is proven here against the exact
 * function the provider calls, and the Playwright spec covers
 * the visible journeys (double failure = one toast; Ctrl+S and
 * Save/Discard-and-Leave confirmations).
 *
 * Matrix:
 * - window: identical message+severity within 1.5 s of the last
 *   attempt collapses (boundaries mirror MenuBar's TASK-443
 *   guard: exactly 1_500 ms is a new toast); a repeat re-arms
 *   the window from `lastRepeatedAt`, so a chain of repeats
 *   each <1.5 s apart keeps collapsing past 1.5 s from creation
 * - expiry: collapsing never moves `createdAt`, and a toast at
 *   the 5 s auto-dismiss horizon is no longer collapsible
 * - distinctness: different message or different severity never
 *   collapses, even inside the window
 * - wording: the code saved/discarded confirmations name the
 *   file when known and degrade to the bare phrase otherwise
 */

import {
  TOAST_AUTO_DISMISS_MS,
  TOAST_DEDUPE_WINDOW_MS,
  codeDiscardedMessage,
  codeSavedMessage,
  findCollapsedToast,
  type ToastLike,
} from "./toast-feedback";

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

const toast = (over: Partial<ToastLike> = {}): ToastLike => ({
  id: "toast_1",
  message: "Undo failed: x",
  severity: "error",
  createdAt: 0,
  ...over,
});

// ── dedupe window ───────────────────────────────────────────────────

function proofWindow(): void {
  const queue = [toast()];
  eq(
    findCollapsedToast(queue, "Undo failed: x", "error", 0)?.id,
    "toast_1",
    "window: immediate repeat collapses",
  );
  check(
    findCollapsedToast(queue, "Undo failed: x", "error", 1_499) !== null,
    "window: repeat at 1499ms still collapses",
  );
  eq(
    findCollapsedToast(queue, "Undo failed: x", "error", 1_500),
    null,
    "window: repeat exactly at 1500ms is a new toast (TASK-443 boundary)",
  );
  eq(
    findCollapsedToast(queue, "Undo failed: x", "error", 3_000),
    null,
    "window: repeat after a quiet gap is a new toast",
  );
  // A collapsed repeat re-arms the window from its own attempt:
  // created at 0, repeated at 1400, again at 2800 (<1500 after
  // the repeat, >1500 after creation) still collapses.
  const repeated = [toast({ lastRepeatedAt: 1_400 })];
  check(
    findCollapsedToast(repeated, "Undo failed: x", "error", 2_800) !== null,
    "window: chained repeat collapses from lastRepeatedAt, not createdAt",
  );
  eq(
    findCollapsedToast(repeated, "Undo failed: x", "error", 2_900),
    null,
    "window: chain breaks once a gap reaches the window",
  );
  eq(
    TOAST_DEDUPE_WINDOW_MS,
    1_500,
    "window: constant matches the MenuBar TASK-443 precedent",
  );
}

// ── expiry ──────────────────────────────────────────────────────────

function proofExpiry(): void {
  const rearmed = [toast({ lastRepeatedAt: 4_800 })];
  check(
    findCollapsedToast(rearmed, "Undo failed: x", "error", 4_999) !== null,
    "expiry: re-armed toast collapsible just before the horizon",
  );
  eq(
    findCollapsedToast(rearmed, "Undo failed: x", "error", 5_000),
    null,
    "expiry: toast at the 5s horizon is no longer collapsible",
  );
  eq(
    findCollapsedToast(
      [toast({ createdAt: 10_000 })],
      "Undo failed: x",
      "error",
      20_000,
    ),
    null,
    "expiry: long-expired toast never collapses a fresh repeat",
  );
  eq(
    TOAST_AUTO_DISMISS_MS,
    5_000,
    "expiry: constant matches the provider auto-dismiss",
  );
}

// ── distinctness ────────────────────────────────────────────────────

function proofDistinctness(): void {
  const queue = [
    toast({ id: "a", message: "Save failed: boom", severity: "error" }),
    toast({ id: "b", message: "Saved", severity: "success" }),
  ];
  eq(
    findCollapsedToast(queue, "Other failure", "error", 100),
    null,
    "distinct: different message never collapses",
  );
  eq(
    findCollapsedToast(queue, "Save failed: boom", "warning", 100),
    null,
    "distinct: same message, different severity never collapses",
  );
  eq(
    findCollapsedToast(queue, "Saved", "error", 100),
    null,
    "distinct: success text at error severity never collapses",
  );
  eq(
    findCollapsedToast([], "Save failed: boom", "error", 100),
    null,
    "distinct: empty queue never collapses",
  );
  eq(
    findCollapsedToast(queue, "Saved", "success", 100)?.id,
    "b",
    "distinct: the matching toast is picked among several",
  );
}

// ── confirmation wording ────────────────────────────────────────────

function proofWording(): void {
  eq(
    codeSavedMessage("main.rs"),
    'Saved code file "main.rs"',
    "wording: saved names the file",
  );
  eq(
    codeSavedMessage(null),
    "Saved code file",
    "wording: saved without a name degrades to the bare phrase",
  );
  eq(
    codeSavedMessage("  "),
    "Saved code file",
    "wording: blank name degrades to the bare phrase",
  );
  eq(
    codeDiscardedMessage("main.rs"),
    'Discarded changes in "main.rs"',
    "wording: discarded names the file",
  );
  eq(
    codeDiscardedMessage(undefined),
    "Discarded code changes",
    "wording: discarded without a name degrades to the bare phrase",
  );
}

proofWindow();
proofExpiry();
proofDistinctness();
proofWording();
console.log(`toast-feedback: all ${assertions} assertions passed`);
