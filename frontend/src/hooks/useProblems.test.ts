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
 * - TASK-701: per-source slices (primary/override/dirty/sprite)
 *   keep their own last valid read, error and generation; a valid
 *   `[]` clears only its own source, a failed source keeps its
 *   stale read without making the snapshot look all-fresh
 *   (`lastObservedAt` is the oldest source time, never max)
 * - TASK-701 disorder: a late general fetch must not overwrite a
 *   newer sprite poll (and vice versa) — generations decide, not
 *   completion order; a newer sprite failure blocks an older
 *   available poll; a primary failure still applies the secondary
 *   observations carried by the same pass
 */

import type {
  SpriteIssuesResult,
  ValidationIssue,
  ValidationIssuesResult,
  ValidationSourceObservation,
  ValidationSourceObservations,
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

const spriteAvailable = (
  issues: ValidationIssue[],
  generation?: number,
): SpriteIssuesResult =>
  generation === undefined
    ? { status: "available", issues }
    : { status: "available", issues, generation, observedAt: 0 };

function srcAvail(
  items: ValidationIssue[],
  generation: number,
): ValidationSourceObservation {
  return { status: "available", items, generation, observedAt: 0 };
}

function srcFail(
  status: "invalid" | "absent",
  error: string,
  generation: number,
): ValidationSourceObservation {
  return { status, error, generation };
}

function spriteSourceFrom(
  sprite: SpriteIssuesResult,
  fallbackGeneration: number,
): ValidationSourceObservation {
  if (sprite.status === "available") {
    return srcAvail(sprite.issues, sprite.generation ?? fallbackGeneration);
  }
  return srcFail(
    sprite.status,
    sprite.error,
    sprite.generation ?? fallbackGeneration,
  );
}

function spriteResultFrom(
  observation: ValidationSourceObservation,
): SpriteIssuesResult {
  return observation.status === "available"
    ? {
        status: "available",
        issues: observation.items,
        generation: observation.generation,
        observedAt: observation.observedAt,
      }
    : {
        status: observation.status,
        error: observation.error,
        generation: observation.generation,
      };
}

// Each call is a newer aggregator pass: per-source generations grow
// together, as the real counters do pass over pass.
let passCounter = 0;

const baseAvailable = (
  issues: ValidationIssue[],
  sprite: SpriteIssuesResult,
  localIssues: ValidationIssue[] = [],
): ValidationIssuesResult => {
  const generation = ++passCounter;
  return {
    status: "available",
    issues: [...issues, ...localIssues],
    sprite,
    sources: {
      primary: srcAvail(issues, generation),
      override: srcAvail([], generation),
      dirty: srcAvail([], generation),
      sprite: spriteSourceFrom(sprite, generation),
    },
    localIssues,
    generation,
    observedAt: 0,
  };
};

function mkAvailable(
  sources: ValidationSourceObservations,
  localIssues: ValidationIssue[] = [],
): ValidationIssuesResult {
  const items = (o: ValidationSourceObservation): ValidationIssue[] =>
    o.status === "available" ? o.items : [];
  return {
    status: "available",
    issues: [
      ...items(sources.primary),
      ...items(sources.override),
      ...items(sources.dirty),
      ...localIssues,
    ],
    sprite: spriteResultFrom(sources.sprite),
    sources,
    localIssues,
    generation: sources.primary.generation,
    observedAt: 0,
  };
}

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
    !snap4.stale &&
      snap4.spriteError === null &&
      snap4.spriteObservedAt === 8000 &&
      snap4.sourceObservedAt.primary === 1000 &&
      snap4.lastObservedAt === 1000,
    "available empty sprite list: sprite fresh at t=8000, base still t=1000 — snapshot not announced all-fresh (min, not max)",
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
      snap5.lastObservedAt === 1000 &&
      snap5.spriteObservedAt === 8000,
    "invalid base fetch: error shown, stale, per-source times kept (primary t=1000, sprite t=8000)",
  );
  eq(
    observationAgeMs(snap5.lastObservedAt, 9000),
    8000,
    "invalid base fetch: oldest observation age is 8000ms at t=9000",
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
    primary: {
      issues: [issue("w1"), issue("sprite-image-old.png")],
      observedAt: 100,
      error: null,
      generation: 1,
    },
    sprite: {
      issues: [issue("sprite-image-old.png")],
      observedAt: 100,
      error: null,
      generation: 1,
    },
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
      snap.sourceObservedAt.primary === 2000 &&
      snap.spriteObservedAt === 1000 &&
      snap.lastObservedAt === 1000,
    "base pass with invalid sprite slice: stale sprite (t=1000), fresh base (t=2000), snapshot fresh-as-of oldest source",
  );
}

function proofOutOfOrderAndPartialErrors(): void {
  const w1 = issue("w1");
  const w2 = issue("w2");
  const ov1 = issue("override-orphaned-inst1");
  const ov2 = issue("override-stale-inst2");
  const di1 = issue("dirty-scene-scene1");
  const spA = issue("sprite-image-a.png");
  const spB = issue("sprite-image-b.png");
  const spC = issue("sprite-image-c.png");
  const spZ = issue("sprite-image-z.png");
  const local1 = issue("schema-local1");

  // ── Disorder: general fetch vs sprite poll race (TASK-701) ──
  // t=1000: pass gen1 observes every source.
  const s1 = applyBaseObservation(
    createInitialProblemsState(),
    mkAvailable({
      primary: srcAvail([w1], 1),
      override: srcAvail([ov1], 1),
      dirty: srcAvail([di1], 1),
      sprite: srcAvail([spA], 1),
    }),
    1000,
  );
  eq(
    ids(s1),
    [
      "w1",
      "override-orphaned-inst1",
      "dirty-scene-scene1",
      "sprite-image-a.png",
    ],
    "disorder setup: all four slices shown separately",
  );

  // t=3000: a sprite poll that started after the next general pass
  // (sprite gen3) completes first and applies.
  const s2 = applySpriteObservation(s1, spriteAvailable([spB], 3), 3000);
  eq(
    ids(s2),
    [
      "w1",
      "override-orphaned-inst1",
      "dirty-scene-scene1",
      "sprite-image-b.png",
    ],
    "sprite poll gen3: sprite slice replaced, base slices kept",
  );

  // t=4000: the general pass started earlier (gen2 everywhere)
  // finishes late. Its primary slice is newer (gen2 > 1) and
  // applies, but its sprite slice (gen2 < 3) must not overwrite
  // the newer poll.
  const s3 = applyBaseObservation(
    s2,
    mkAvailable({
      primary: srcAvail([w2], 2),
      override: srcAvail([ov1], 2),
      dirty: srcAvail([di1], 2),
      sprite: srcAvail([spA], 2),
    }),
    4000,
  );
  const snap3 = problemsSnapshotFromState(s3);
  eq(
    snap3.issues.map((i) => i.id),
    [
      "w2",
      "override-orphaned-inst1",
      "dirty-scene-scene1",
      "sprite-image-b.png",
    ],
    "late general fetch: primary replaced, stale sprite slice dropped (gen2 < gen3)",
  );
  check(
    snap3.spriteObservedAt === 3000 &&
      snap3.sourceObservedAt.primary === 4000 &&
      snap3.lastObservedAt === 3000 &&
      snap3.sourceGenerations.sprite === 3 &&
      snap3.sourceGenerations.primary === 2 &&
      !snap3.stale,
    "late general fetch: sprite timestamp/generation kept, snapshot fresh-as-of t=3000",
  );

  // A late sprite poll (gen2) landing after that is dropped too.
  const s4 = applySpriteObservation(s3, spriteAvailable([spA], 2), 6000);
  eq(
    ids(s4),
    [
      "w2",
      "override-orphaned-inst1",
      "dirty-scene-scene1",
      "sprite-image-b.png",
    ],
    "late sprite poll gen2: dropped, newer sprite read kept",
  );

  // t=7000: a general pass whose sprite slice is genuinely newer
  // (gen4) does replace the sprite slice.
  const s5 = applyBaseObservation(
    s4,
    mkAvailable({
      primary: srcAvail([w2], 4),
      override: srcAvail([ov1], 4),
      dirty: srcAvail([di1], 4),
      sprite: srcAvail([spC], 4),
    }),
    7000,
  );
  check(
    ids(s5).includes("sprite-image-c.png") &&
      problemsSnapshotFromState(s5).spriteObservedAt === 7000,
    "general pass with newer sprite gen4: sprite slice replaced at t=7000",
  );

  // A newer sprite failure (gen5) applies as an error and then
  // blocks an older available poll (gen4) from resurrecting freshness.
  const s6 = applySpriteObservation(
    s5,
    { status: "invalid", error: "sprite gen5 corrupt", generation: 5 },
    8000,
  );
  const s7 = applySpriteObservation(s6, spriteAvailable([spZ], 4), 9000);
  const snap7 = problemsSnapshotFromState(s7);
  check(
    ids(s7).includes("sprite-image-c.png") &&
      snap7.spriteError === "sprite gen5 corrupt" &&
      snap7.stale &&
      snap7.spriteObservedAt === 7000,
    "newer sprite failure blocks older available poll: stale read kept, marked stale",
  );

  // ── Partial errors: [] clears only its own source (TASK-701) ──
  const p1 = applyBaseObservation(
    createInitialProblemsState(),
    mkAvailable(
      {
        primary: srcAvail([w1], 1),
        override: srcAvail([ov1], 1),
        dirty: srcAvail([di1], 1),
        sprite: srcAvail([], 1),
      },
      [local1],
    ),
    1000,
  );
  eq(
    ids(p1),
    ["w1", "override-orphaned-inst1", "dirty-scene-scene1", "schema-local1"],
    "partial setup: primary+override+dirty+local shown",
  );

  // t=2000: override corrupt, dirty valid [], primary new issue.
  const p2 = applyBaseObservation(
    p1,
    mkAvailable({
      primary: srcAvail([w2], 2),
      override: srcFail("invalid", "get_resync_reports: corrupt", 2),
      dirty: srcAvail([], 2),
      sprite: srcAvail([], 2),
    }),
    2000,
  );
  const snapP2 = problemsSnapshotFromState(p2);
  eq(
    snapP2.issues.map((i) => i.id),
    ["w2", "override-orphaned-inst1"],
    "partial failure: dirty [] cleared only dirty, override failure kept its stale read, primary replaced",
  );
  check(
    snapP2.stale &&
      snapP2.sourceErrors.override === "get_resync_reports: corrupt" &&
      snapP2.sourceErrors.primary === null &&
      snapP2.sourceObservedAt.override === 1000 &&
      snapP2.sourceObservedAt.dirty === 2000 &&
      snapP2.sourceObservedAt.primary === 2000 &&
      snapP2.lastObservedAt === 1000 &&
      snapP2.error === "get_resync_reports: corrupt",
    "partial failure: override stale at t=1000, others fresh at t=2000, snapshot not announced all-fresh",
  );

  // t=3000: override valid [] now clears only the override slice.
  const p3 = applyBaseObservation(
    p2,
    mkAvailable({
      primary: srcAvail([w2], 3),
      override: srcAvail([], 3),
      dirty: srcAvail([], 3),
      sprite: srcAvail([], 3),
    }),
    3000,
  );
  const snapP3 = problemsSnapshotFromState(p3);
  eq(
    snapP3.issues.map((i) => i.id),
    ["w2"],
    "valid [] per source: override cleared, primary kept",
  );
  check(
    !snapP3.stale &&
      snapP3.sourceErrors.override === null &&
      snapP3.lastObservedAt === 3000,
    "valid [] per source: stale cleared, all sources observed at t=3000",
  );

  // ── Primary failure carrying secondary observations ──
  // The primary slice keeps its last valid read (stale, error
  // shown) while the same pass's override/sprite observations
  // still apply to their own slices.
  const p4 = applyBaseObservation(
    p3,
    {
      status: "invalid",
      error: "get_validation_issues_wasm: corrupt",
      sources: {
        primary: srcFail("invalid", "get_validation_issues_wasm: corrupt", 4),
        override: srcAvail([ov2], 4),
        dirty: srcAvail([], 4),
        sprite: srcAvail([spZ], 4),
      },
    },
    4000,
  );
  const snapP4 = problemsSnapshotFromState(p4);
  eq(
    snapP4.issues.map((i) => i.id),
    ["w2", "override-stale-inst2", "sprite-image-z.png"],
    "primary failure with secondaries: primary stale kept, override and sprite applied",
  );
  check(
    snapP4.stale &&
      snapP4.error === "get_validation_issues_wasm: corrupt" &&
      snapP4.sourceObservedAt.primary === 3000 &&
      snapP4.sourceObservedAt.override === 4000 &&
      snapP4.sourceObservedAt.sprite === 4000,
    "primary failure with secondaries: primary error at t=3000 read, secondaries fresh at t=4000",
  );
}

// ── main ─────────────────────────────────────────────────────────────

proofLifecycle();
proofSpritePrunesBaseCache();
proofBaseSpriteSliceFailureKeepsLastSprite();
proofOutOfOrderAndPartialErrors();
console.log(
  `USEPROBLEMS NODE PROOF (TASK-675): PASS (${assertions} assertions)`,
);
