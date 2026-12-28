/**
 * Headless node proof for the `useProblems` observation transitions
 * (TASK-675). Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`), same harness
 * as `toast-feedback.test.ts`.
 *
 * Why this layer: the hook is a module-level external store; its
 * keep-last-observation semantics live in the pure
 * `applyBaseObservation` / `applySpriteObservation` transitions this
 * proof drives with injected timestamps — the exact functions the
 * store folds real discriminated results through. The bridge-facing
 * half (shared decoder, single aggregator pass) is proven in
 * `validation-center.test.ts`.
 *
 * Matrix:
 * - available base + sprite → issues shown, observed stamped
 * - invalid/absent sprite poll → last sprite observation kept,
 *   `stale` set, `lastObservedAt` unchanged (age keeps growing)
 * - available empty sprite list → sprite alerts retired, base kept
 * - available sprite poll prunes sprite-derived ids from base
 *   cache (TASK-382)
 * - invalid/absent base → last base observation kept with error
 * - available empty base list → alerts retired (valid empty only)
 */

import type {
  SpriteIssuesResult,
  ValidationIssue,
  ValidationIssuesResult,
} from "../services/validation-center";
import {
  applyBaseObservation,
  applySpriteObservation,
  createInitialProblemsState,
  observationAgeMs,
  problemsSnapshotFromState,
  type ProblemsStoreState,
} from "./useProblems";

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

function issue(id: string): ValidationIssue {
  return {
    id,
    severity: "error",
    category: "catalog",
    domain: "asset",
    code: `code_${id}`,
    message: `message ${id}`,
  };
}

function ids(state: ProblemsStoreState): string[] {
  return problemsSnapshotFromState(state).issues.map((i) => i.id);
}

const spriteAvailable = (issues: ValidationIssue[]): SpriteIssuesResult => ({
  status: "available",
  issues,
});

const baseAvailable = (
  issues: ValidationIssue[],
  sprite: SpriteIssuesResult,
): ValidationIssuesResult => ({
  status: "available",
  issues,
  sprite,
  observedAt: 0,
});

function proofLifecycle(): void {
  const spriteIssue = issue("sprite-image-hero.png");
  const baseIssue = issue("w1");

  const initial = createInitialProblemsState();
  const initialSnap = problemsSnapshotFromState(initial);
  check(
    initialSnap.loading &&
      initialSnap.issues.length === 0 &&
      initialSnap.lastObservedAt === null &&
      !initialSnap.stale,
    "initial: loading, empty, no observation yet",
  );
  eq(observationAgeMs(null, 5000), null, "age: no observation has no age");

  // t=1000: one aggregator pass observes base + sprite together.
  const s1 = applyBaseObservation(
    initial,
    baseAvailable([baseIssue], spriteAvailable([spriteIssue])),
    1000,
  );
  const snap1 = problemsSnapshotFromState(s1);
  eq(
    snap1.issues.map((i) => i.id),
    ["w1", "sprite-image-hero.png"],
    "available base+sprite: both slices shown",
  );
  check(
    !snap1.loading &&
      snap1.error === null &&
      snap1.spriteError === null &&
      !snap1.stale &&
      snap1.lastObservedAt === 1000,
    "available base+sprite: settled, fresh, observed at t=1000",
  );

  // t=6000: sprite poll returns a corrupt payload. The last sprite
  // observation must survive, marked stale with its age visible.
  const s2 = applySpriteObservation(
    s1,
    { status: "invalid", error: "get_sprite_image_diagnostics: corrupt" },
    6000,
  );
  const snap2 = problemsSnapshotFromState(s2);
  eq(
    ids(s2),
    ["w1", "sprite-image-hero.png"],
    "invalid sprite poll: last sprite alert kept, not retired as empty",
  );
  check(
    snap2.stale &&
      snap2.spriteError !== null &&
      snap2.error === null &&
      snap2.lastObservedAt === 1000,
    "invalid sprite poll: stale flagged, observation time unchanged",
  );
  eq(
    observationAgeMs(snap2.lastObservedAt, 6000),
    5000,
    "invalid sprite poll: carried-over observation is 5000ms old at t=6000",
  );

  // t=7000: sprite getter gone entirely — same keep-last semantics.
  const s3 = applySpriteObservation(
    s2,
    { status: "absent", error: "get_sprite_image_diagnostics unavailable" },
    7000,
  );
  eq(
    ids(s3),
    ["w1", "sprite-image-hero.png"],
    "absent sprite poll: last sprite alert still kept",
  );
  eq(
    problemsSnapshotFromState(s3).lastObservedAt,
    1000,
    "absent sprite poll: observation time still t=1000",
  );

  // t=8000: a valid empty sprite list is the only thing that may
  // retire the sprite alert; the base alert stays.
  const s4 = applySpriteObservation(s3, spriteAvailable([]), 8000);
  const snap4 = problemsSnapshotFromState(s4);
  eq(
    ids(s4),
    ["w1"],
    "available empty sprite list: sprite alert retired, base alert kept",
  );
  check(
    !snap4.stale && snap4.spriteError === null && snap4.lastObservedAt === 8000,
    "available empty sprite list: fresh again, observed at t=8000",
  );

  // t=9000: base fetch fails — last base observation kept, stale.
  const s5 = applyBaseObservation(
    s4,
    { status: "invalid", error: "wasm payload corrupt" },
    9000,
  );
  const snap5 = problemsSnapshotFromState(s5);
  eq(ids(s5), ["w1"], "invalid base fetch: last base alert kept");
  check(
    snap5.stale &&
      snap5.error === "wasm payload corrupt" &&
      snap5.lastObservedAt === 8000,
    "invalid base fetch: error shown, stale, observation time kept",
  );
  eq(
    observationAgeMs(snap5.lastObservedAt, 9000),
    1000,
    "invalid base fetch: observation age is 1000ms at t=9000",
  );

  // t=10000: valid empty base (+ sprite) lists retire everything.
  const s6 = applyBaseObservation(
    s5,
    baseAvailable([], spriteAvailable([])),
    10000,
  );
  const snap6 = problemsSnapshotFromState(s6);
  eq(snap6.issues, [], "available empty base list: all alerts retired");
  check(
    !snap6.stale && snap6.error === null && snap6.lastObservedAt === 10000,
    "available empty base list: fresh empty state observed at t=10000",
  );
}

function proofSpritePrunesBaseCache(): void {
  // TASK-382: a sprite-derived id sitting in the base cache (seeded
  // by an older aggregator pass) is pruned by the next available
  // sprite poll, even when that poll's list is empty.
  const seeded: ProblemsStoreState = {
    ...createInitialProblemsState(),
    baseIssues: [issue("w1"), issue("sprite-image-old.png")],
    spriteIssues: [issue("sprite-image-old.png")],
    baseObservedAt: 100,
    spriteObservedAt: 100,
    baseSettled: true,
  };
  const pruned = applySpriteObservation(seeded, spriteAvailable([]), 200);
  eq(
    ids(pruned),
    ["w1"],
    "sprite prune: available poll prunes sprite-derived ids from base cache",
  );

  // …but an invalid poll must not prune anything.
  const kept = applySpriteObservation(
    seeded,
    { status: "invalid", error: "corrupt" },
    200,
  );
  eq(
    ids(kept),
    ["w1", "sprite-image-old.png"],
    "sprite prune: invalid poll prunes nothing",
  );
}

function proofBaseSpriteSliceFailureKeepsLastSprite(): void {
  const spriteIssue = issue("sprite-image-hero.png");
  const s1 = applyBaseObservation(
    createInitialProblemsState(),
    baseAvailable([issue("w1")], spriteAvailable([spriteIssue])),
    1000,
  );
  // Refresh pass: base is available with a new issue, but its sprite
  // slice came back invalid — the previous sprite alert survives
  // while the base slice moves on.
  const s2 = applyBaseObservation(
    s1,
    baseAvailable([issue("w2")], {
      status: "invalid",
      error: "get_sprite_image_diagnostics: corrupt",
    }),
    2000,
  );
  const snap = problemsSnapshotFromState(s2);
  eq(
    snap.issues.map((i) => i.id),
    ["w2", "sprite-image-hero.png"],
    "base pass with invalid sprite slice: base replaced, sprite kept",
  );
  check(
    snap.stale &&
      snap.error === null &&
      snap.spriteError !== null &&
      snap.lastObservedAt === 2000,
    "base pass with invalid sprite slice: stale sprite, fresh base timestamp",
  );
}

// ── main ─────────────────────────────────────────────────────────────

proofLifecycle();
proofSpritePrunesBaseCache();
proofBaseSpriteSliceFailureKeepsLastSprite();
console.log(
  `USEPROBLEMS NODE PROOF (TASK-675): PASS (${assertions} assertions)`,
);
