/**
 * useProblems — shared problems snapshot for the Problems tab and its
 * dock badge (TASK-341).
 *
 * One fetch, one snapshot: BottomDock (badge) and ProblemsTab (list)
 * both read this store, so the badge can never disagree with the list
 * it stands for. A single store is also required by the source
 * itself: the unified aggregation drains the one-shot schema/AI
 * registries in validation-center (their getters clear the batch), so
 * a second independent fetch by the badge would drain issues before
 * the panel ever saw them.
 *
 * Semantics (TASK-675):
 * - base issues come from the current unified aggregator
 *   (`getAllValidationIssuesResult`), whose single pass also carries
 *   the initial sprite observation — there is no separate initial
 *   sprite query;
 * - sprite diagnostics are re-polled every 5s through the same
 *   shared decoder/mapper in validation-center and merged by id
 *   (last wins);
 * - every observation is discriminated (`available` / `invalid` /
 *   `absent`): on `invalid`/`absent` the last known issues are kept
 *   and the snapshot reports `stale` with `lastObservedAt`, so the
 *   age of the carried-over observation stays visible; alerts are
 *   retired only by an `available` list (a valid empty list clears
 *   its slice);
 * - `loading` stays true until the first base fetch settles.
 *
 * The slice transitions live in the pure `applyBaseObservation` /
 * `applySpriteObservation` functions below (proven headlessly in
 * `useProblems.test.ts`); this module only owns the subscription,
 * the in-flight dedupe, and the 5s poll cadence.
 */
import { useSyncExternalStore } from "react";
import {
  fetchSpriteIssues,
  getAllValidationIssuesResult,
  type SpriteIssuesResult,
  type ValidationIssue,
  type ValidationIssuesResult,
} from "../services/validation-center";

/**
 * TASK-382: sprite-derived issue ids (mirrors the id schemes minted by
 * `mapSpriteDiagnostics` in validation-center). A successful sprite
 * observation is the freshest truth for these codes — it must also
 * prune them from the cached base snapshot, or a diagnostic already
 * pruned at the bridge (asset cleared/substituted) would keep
 * rendering from `baseIssues` until the next base refetch.
 */
function isSpriteDerivedId(id: string): boolean {
  return (
    id.startsWith("sprite-image-") ||
    id.startsWith("sprite-material-") ||
    id.startsWith("texture-profile-")
  );
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Pure per-slice observation state behind the shared snapshot. */
export interface ProblemsStoreState {
  baseIssues: ValidationIssue[];
  spriteIssues: ValidationIssue[];
  /** Epoch ms of the last `available` base observation, if any. */
  baseObservedAt: number | null;
  /** Epoch ms of the last `available` sprite observation, if any. */
  spriteObservedAt: number | null;
  /** Last base failure; kept issues from before it are stale. */
  baseError: string | null;
  /** Last sprite failure; kept issues from before it are stale. */
  spriteError: string | null;
  /** True once the first base attempt has settled (success or failure). */
  baseSettled: boolean;
}

export function createInitialProblemsState(): ProblemsStoreState {
  return {
    baseIssues: [],
    spriteIssues: [],
    baseObservedAt: null,
    spriteObservedAt: null,
    baseError: null,
    spriteError: null,
    baseSettled: false,
  };
}

/**
 * Fold one discriminated aggregation result into the state. On
 * `available` the base slice is replaced (a valid empty list retires
 * its alerts) and the sprite slice follows its own discriminated
 * status from the same pass; on `invalid`/`absent` both slices and
 * their observation timestamps are kept untouched.
 */
export function applyBaseObservation(
  state: ProblemsStoreState,
  result: ValidationIssuesResult,
  now: number,
): ProblemsStoreState {
  if (result.status !== "available") {
    return { ...state, baseError: result.error, baseSettled: true };
  }
  const baseIssues = result.issues.filter((i) => !isSpriteDerivedId(i.id));
  if (result.sprite.status === "available") {
    return {
      ...state,
      baseIssues,
      baseObservedAt: now,
      baseError: null,
      baseSettled: true,
      spriteIssues: result.sprite.issues,
      spriteObservedAt: now,
      spriteError: null,
    };
  }
  return {
    ...state,
    baseIssues,
    baseObservedAt: now,
    baseError: null,
    baseSettled: true,
    spriteError: result.sprite.error,
  };
}

/**
 * Fold one discriminated sprite poll into the state. Only an
 * `available` poll replaces the sprite slice (and prunes
 * sprite-derived ids from the base cache, TASK-382); `invalid` /
 * `absent` keep the last sprite observation and its timestamp.
 */
export function applySpriteObservation(
  state: ProblemsStoreState,
  result: SpriteIssuesResult,
  now: number,
): ProblemsStoreState {
  if (result.status !== "available") {
    return { ...state, spriteError: result.error };
  }
  return {
    ...state,
    spriteIssues: result.issues,
    spriteObservedAt: now,
    spriteError: null,
    baseIssues: state.baseIssues.filter((i) => !isSpriteDerivedId(i.id)),
  };
}

export interface ProblemsSnapshot {
  issues: ValidationIssue[];
  loading: boolean;
  /**
   * Message of the last base-fetch failure (TASK-343 made the legacy
   * aggregation throw instead of returning a false empty list; the
   * discriminated aggregator reports it here). Surfaced so callers
   * can render an error state; the badge simply counts the issues
   * that did load. Kept issues from before the failure stay listed.
   */
  error: string | null;
  /** Last sprite-poll failure, if the sprite slice is carried over. */
  spriteError: string | null;
  /**
   * Epoch ms of the newest `available` observation behind `issues`
   * (TASK-675), or null before the first one. Failures never move
   * it, so `observationAgeMs(lastObservedAt, now)` is the age of the
   * data being shown.
   */
  lastObservedAt: number | null;
  /** True when a slice is showing a carried-over observation after a failure. */
  stale: boolean;
}

export function problemsSnapshotFromState(
  state: ProblemsStoreState,
): ProblemsSnapshot {
  const byId = new Map<string, ValidationIssue>();
  for (const issue of [...state.baseIssues, ...state.spriteIssues]) {
    byId.set(issue.id, issue);
  }
  const observed = [state.baseObservedAt, state.spriteObservedAt].filter(
    (t): t is number => t !== null,
  );
  return {
    issues: [...byId.values()],
    loading: !state.baseSettled,
    error: state.baseError,
    spriteError: state.spriteError,
    lastObservedAt: observed.length > 0 ? Math.max(...observed) : null,
    stale: state.baseError !== null || state.spriteError !== null,
  };
}

/** Age in ms of an observation taken at `lastObservedAt` (null if none). */
export function observationAgeMs(
  lastObservedAt: number | null,
  now: number,
): number | null {
  if (lastObservedAt === null) return null;
  return Math.max(0, now - lastObservedAt);
}

let storeState: ProblemsStoreState = createInitialProblemsState();
let snapshot: ProblemsSnapshot = problemsSnapshotFromState(storeState);
let baseInFlight: Promise<void> | null = null;
let spriteInFlight: Promise<void> | null = null;
let started = false;
const listeners = new Set<() => void>();

function emit(): void {
  listeners.forEach((listener) => listener());
}

function recompute(): void {
  snapshot = problemsSnapshotFromState(storeState);
  emit();
}

function fetchBase(): Promise<void> {
  if (baseInFlight) return baseInFlight;
  baseInFlight = (async () => {
    try {
      // Single aggregator pass: also carries the initial sprite
      // observation, so startup needs no separate sprite query.
      const result = await getAllValidationIssuesResult();
      storeState = applyBaseObservation(storeState, result, Date.now());
      if (result.status !== "available") {
        console.warn("[useProblems] validation unavailable:", result.error);
      } else if (result.sprite.status !== "available") {
        console.warn(
          "[useProblems] sprite diagnostics unavailable:",
          result.sprite.error,
        );
      }
    } catch (error) {
      // Defensive: the discriminated aggregator never throws, but a
      // throw must still keep the last observation, not clear it.
      console.warn("[useProblems] validation unavailable:", error);
      storeState = applyBaseObservation(
        storeState,
        { status: "invalid", error: errorText(error) },
        Date.now(),
      );
    } finally {
      baseInFlight = null;
      recompute();
    }
  })();
  return baseInFlight;
}

function pollSprite(): Promise<void> {
  if (spriteInFlight) return spriteInFlight;
  spriteInFlight = (async () => {
    try {
      const result = await fetchSpriteIssues();
      storeState = applySpriteObservation(storeState, result, Date.now());
      if (result.status !== "available") {
        console.warn(
          "[useProblems] sprite diagnostics unavailable:",
          result.error,
        );
      }
    } catch (error) {
      console.warn("[useProblems] sprite diagnostics unavailable:", error);
      storeState = applySpriteObservation(
        storeState,
        { status: "absent", error: errorText(error) },
        Date.now(),
      );
    } finally {
      spriteInFlight = null;
      recompute();
    }
  })();
  return spriteInFlight;
}

function ensureStarted(): void {
  if (started) return;
  started = true;
  void fetchBase();
  // TASK-68 cadence, now at store lifetime so the dock badge stays
  // fresh while the Problems tab is not open. The first sprite
  // observation already rode the aggregator pass above (TASK-675:
  // one initial query), so polling starts here, not at startup.
  if (typeof window !== "undefined") {
    window.setInterval(() => void pollSprite(), 5000);
  }
}

/** Re-run the base validation fetch (panel mount / manual refresh). */
export function refreshProblems(): Promise<void> {
  ensureStarted();
  return fetchBase();
}

function subscribe(listener: () => void): () => void {
  ensureStarted();
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): ProblemsSnapshot {
  return snapshot;
}

export function useProblems(): ProblemsSnapshot {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
