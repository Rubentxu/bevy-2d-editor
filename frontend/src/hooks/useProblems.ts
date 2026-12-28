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
 * Semantics (TASK-675, per-source since TASK-701):
 * - base issues come from the current unified aggregator
 *   (`getAllValidationIssuesResult`), whose single pass also carries
 *   the initial sprite observation — there is no separate initial
 *   sprite query;
 * - sprite diagnostics ride the shared session/revision-scoped
 *   diagnostics observation (TASK-721): one single-flight read per
 *   getter shared with ComponentCard/SpriteAssetField/
 *   TextureProfileControl, invalidated by scene event or revision
 *   with a 5s slow fallback, and mapped with the same shared decoder/
 *   mapper in validation-center (merged by id, last wins);
 * - every source (primary / override / dirty / sprite) keeps its own
 *   discriminated status, generation and last valid read: on
 *   `invalid`/`absent` only that source's last known issues are kept
 *   (marked stale via its error), and only an `available` list
 *   replaces its slice — a valid empty list clears exactly that
 *   slice, never the others;
 * - each observation carries the generation allocated when its
 *   query started, so a late-finishing older query (general fetch
 *   vs sprite poll race) is dropped instead of overwriting newer
 *   information;
 * - the snapshot exposes per-source timestamps/errors/generations;
 *   `lastObservedAt` is the *oldest* last-valid observation across
 *   sources (the whole snapshot is only as fresh as its stalest
 *   slice — never `Math.max` across sources), and `stale` is true
 *   while any source carries an error;
 * - `loading` stays true until the first base fetch settles.
 *
 * The slice transitions live in the pure `applyBaseObservation` /
 * `applySpriteObservation` functions below (proven headlessly in
 * `useProblems.test.ts`); this module only owns the subscription and
 * the in-flight base dedupe — the sprite fallback cadence and event/
 * revision invalidation belong to the shared diagnostics observation.
 */
import { useSyncExternalStore } from "react";
import {
  DIAGNOSTICS_CAPABILITIES,
  settledSpriteObservations,
  spriteIssuesResultFromObservations,
  subscribeDiagnostics,
} from "../services/diagnostics-observation";
import {
  getAllValidationIssuesResult,
  nextSpriteDiagnosticsGeneration,
  type SpriteIssuesResult,
  type ValidationIssue,
  type ValidationIssuesResult,
  type ValidationSourceId,
  type ValidationSourceObservation,
} from "../services/validation-center";

/**
 * TASK-382: sprite-derived issue ids (mirrors the id schemes minted by
 * `mapSpriteDiagnostics` in validation-center). A successful sprite
 * observation is the freshest truth for these codes — it must also
 * prune them from the cached base slices, or a diagnostic already
 * pruned at the bridge (asset cleared/substituted) would keep
 * rendering from the base slices until the next base refetch.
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

/** Source ids whose observations the store keeps separately (TASK-701). */
export type ProblemsSourceId = ValidationSourceId;

/**
 * One source's kept observation: its last valid read (`issues` +
 * `observedAt`), its current failure (`error`, null when the last
 * applied observation was `available`), and the generation of the
 * last applied observation (0 = none applied yet).
 */
export interface ProblemsSourceSliceState {
  issues: ValidationIssue[];
  observedAt: number | null;
  error: string | null;
  generation: number;
}

function emptySlice(): ProblemsSourceSliceState {
  return { issues: [], observedAt: null, error: null, generation: 0 };
}

/** Pure per-source observation state behind the shared snapshot. */
export interface ProblemsStoreState {
  primary: ProblemsSourceSliceState;
  override: ProblemsSourceSliceState;
  dirty: ProblemsSourceSliceState;
  sprite: ProblemsSourceSliceState;
  /**
   * Schema/AI issues drained by the last applied pass whose primary
   * source succeeded (the one-shot local registries ride with the
   * primary slice: a primary failure never drains them).
   */
  localIssues: ValidationIssue[];
  /** True once the first base attempt has settled (success or failure). */
  baseSettled: boolean;
}

export function createInitialProblemsState(): ProblemsStoreState {
  return {
    primary: emptySlice(),
    override: emptySlice(),
    dirty: emptySlice(),
    sprite: emptySlice(),
    localIssues: [],
    baseSettled: false,
  };
}

interface SliceObservation {
  status: "available" | "invalid" | "absent";
  items?: ValidationIssue[];
  error?: string;
  generation?: number;
}

/**
 * Fold one source observation into its slice (TASK-701). A
 * late/out-of-order observation — generation not newer than the
 * last applied one — is dropped untouched (same reference back):
 * it must not overwrite fresher issues, timestamps or errors.
 * `available` replaces the slice (a valid `[]` clears exactly this
 * source); `invalid`/`absent` keep the last valid read and mark it
 * stale via `error`. Observations without a generation (legacy
 * literals) always apply.
 */
function applySourceSlice(
  slice: ProblemsSourceSliceState,
  observation: SliceObservation,
  now: number,
): ProblemsSourceSliceState {
  if (
    observation.generation !== undefined &&
    slice.generation > 0 &&
    observation.generation <= slice.generation
  ) {
    return slice;
  }
  if (observation.status === "available") {
    return {
      issues: observation.items ?? [],
      observedAt: now,
      error: null,
      generation: observation.generation ?? slice.generation,
    };
  }
  return {
    issues: slice.issues,
    observedAt: slice.observedAt,
    error: observation.error ?? "unknown validation failure",
    generation: observation.generation ?? slice.generation,
  };
}

function observationFromSource(
  observation: ValidationSourceObservation,
): SliceObservation {
  return observation.status === "available"
    ? {
        status: "available",
        items: observation.items,
        generation: observation.generation,
      }
    : {
        status: observation.status,
        error: observation.error,
        generation: observation.generation,
      };
}

function observationFromSprite(sprite: SpriteIssuesResult): SliceObservation {
  return sprite.status === "available"
    ? {
        status: "available",
        items: sprite.issues,
        generation: sprite.generation,
      }
    : {
        status: sprite.status,
        error: sprite.error,
        generation: sprite.generation,
      };
}

/**
 * Fold one discriminated aggregation result into the state,
 * per source (TASK-701). Each source in `result.sources` is applied
 * to its own slice under the generation guard: an `available` slice
 * replaces (a valid `[]` clears only that source), a failed slice
 * keeps its last valid read marked stale. On a top-level
 * primary failure the secondary observations carried by the same
 * pass still apply to their slices, while the primary slice and
 * the drained local (schema/AI) issues stay untouched. Results
 * without `sources` (pre-TASK-701 literals) keep the former
 * wholesale-base behaviour.
 */
export function applyBaseObservation(
  state: ProblemsStoreState,
  result: ValidationIssuesResult,
  now: number,
): ProblemsStoreState {
  if (result.status !== "available") {
    if (!result.sources) {
      return {
        ...state,
        primary: applySourceSlice(
          state.primary,
          { status: result.status, error: result.error },
          now,
        ),
        sprite: result.sprite
          ? applySourceSlice(
              state.sprite,
              observationFromSprite(result.sprite),
              now,
            )
          : state.sprite,
        baseSettled: true,
      };
    }
    return {
      ...state,
      primary: applySourceSlice(
        state.primary,
        observationFromSource(result.sources.primary),
        now,
      ),
      override: applySourceSlice(
        state.override,
        observationFromSource(result.sources.override),
        now,
      ),
      dirty: applySourceSlice(
        state.dirty,
        observationFromSource(result.sources.dirty),
        now,
      ),
      sprite: applySourceSlice(
        state.sprite,
        observationFromSource(result.sources.sprite),
        now,
      ),
      baseSettled: true,
    };
  }
  if (!result.sources) {
    // Legacy literal without per-source observations: `issues` is
    // the whole base, as before TASK-701.
    const retired = (
      slice: ProblemsSourceSliceState,
    ): ProblemsSourceSliceState => ({
      issues: [],
      observedAt: now,
      error: null,
      generation: slice.generation,
    });
    return {
      ...state,
      primary: applySourceSlice(
        state.primary,
        {
          status: "available",
          items: result.issues.filter((i) => !isSpriteDerivedId(i.id)),
        },
        now,
      ),
      override: retired(state.override),
      dirty: retired(state.dirty),
      localIssues: [],
      sprite: applySourceSlice(
        state.sprite,
        observationFromSprite(result.sprite),
        now,
      ),
      baseSettled: true,
    };
  }
  const primary = applySourceSlice(
    state.primary,
    observationFromSource(result.sources.primary),
    now,
  );
  return {
    ...state,
    primary,
    override: applySourceSlice(
      state.override,
      observationFromSource(result.sources.override),
      now,
    ),
    dirty: applySourceSlice(
      state.dirty,
      observationFromSource(result.sources.dirty),
      now,
    ),
    sprite: applySourceSlice(
      state.sprite,
      observationFromSource(result.sources.sprite),
      now,
    ),
    // Local schema/AI issues were drained by this pass iff its
    // primary observation applied; a late pass must not re-clear
    // (or resurrect) them.
    localIssues:
      primary !== state.primary && result.localIssues !== undefined
        ? result.localIssues
        : state.localIssues,
    baseSettled: true,
  };
}

/**
 * Fold one discriminated sprite poll into the state. Only an
 * applied `available` poll replaces the sprite slice (and prunes
 * sprite-derived ids from the base slices, TASK-382); `invalid` /
 * `absent` — or a late poll dropped by the generation guard —
 * keep the last sprite observation and its timestamp.
 */
export function applySpriteObservation(
  state: ProblemsStoreState,
  result: SpriteIssuesResult,
  now: number,
): ProblemsStoreState {
  const sprite = applySourceSlice(
    state.sprite,
    observationFromSprite(result),
    now,
  );
  if (result.status !== "available" || sprite === state.sprite) {
    return { ...state, sprite };
  }
  const prune = (issues: ValidationIssue[]): ValidationIssue[] =>
    issues.filter((i) => !isSpriteDerivedId(i.id));
  return {
    ...state,
    sprite,
    primary: { ...state.primary, issues: prune(state.primary.issues) },
    override: { ...state.override, issues: prune(state.override.issues) },
    dirty: { ...state.dirty, issues: prune(state.dirty.issues) },
    localIssues: prune(state.localIssues),
  };
}

export interface ProblemsSnapshot {
  issues: ValidationIssue[];
  loading: boolean;
  /**
   * Message of the last base-source failure, primary first, then
   * override, then dirty (TASK-343 made the legacy aggregation throw
   * instead of returning a false empty list; the discriminated
   * aggregator reports failures here). Surfaced so callers can
   * render an error state; the badge simply counts the issues that
   * did load. Kept issues from before the failure stay listed.
   */
  error: string | null;
  /** Last sprite-poll failure, if the sprite slice is carried over. */
  spriteError: string | null;
  /**
   * Epoch ms of the oldest last-valid observation behind `issues`
   * across sources (TASK-701: the snapshot as a whole is only as
   * fresh as its stalest slice — a fresh sprite poll must not make
   * an old base read look current, so this is a min, never
   * `Math.max`), or null before the first one. Failures never move
   * it, so `observationAgeMs(lastObservedAt, now)` is the age of
   * the oldest data being shown. Per-source times are below.
   */
  lastObservedAt: number | null;
  /** Oldest last-valid observation among the base sources, if any. */
  baseObservedAt: number | null;
  /** Last valid sprite observation, if any. */
  spriteObservedAt: number | null;
  /** Per-source last-valid observation times (TASK-701). */
  sourceObservedAt: Record<ProblemsSourceId, number | null>;
  /** Per-source current failure, if that slice is carried over stale. */
  sourceErrors: Record<ProblemsSourceId, string | null>;
  /** Per-source generation of the last applied observation (0 = none). */
  sourceGenerations: Record<ProblemsSourceId, number>;
  /** True when any source is showing a carried-over observation after a failure. */
  stale: boolean;
}

export function problemsSnapshotFromState(
  state: ProblemsStoreState,
): ProblemsSnapshot {
  const byId = new Map<string, ValidationIssue>();
  for (const issue of [
    ...state.primary.issues,
    ...state.override.issues,
    ...state.dirty.issues,
    ...state.localIssues,
    ...state.sprite.issues,
  ]) {
    byId.set(issue.id, issue);
  }
  const sourceObservedAt: Record<ProblemsSourceId, number | null> = {
    primary: state.primary.observedAt,
    override: state.override.observedAt,
    dirty: state.dirty.observedAt,
    sprite: state.sprite.observedAt,
  };
  const sourceErrors: Record<ProblemsSourceId, string | null> = {
    primary: state.primary.error,
    override: state.override.error,
    dirty: state.dirty.error,
    sprite: state.sprite.error,
  };
  const sourceGenerations: Record<ProblemsSourceId, number> = {
    primary: state.primary.generation,
    override: state.override.generation,
    dirty: state.dirty.generation,
    sprite: state.sprite.generation,
  };
  const times = Object.values(sourceObservedAt).filter(
    (t): t is number => t !== null,
  );
  const baseTimes = [state.primary, state.override, state.dirty]
    .map((s) => s.observedAt)
    .filter((t): t is number => t !== null);
  return {
    issues: [...byId.values()],
    loading: !state.baseSettled,
    error: state.primary.error ?? state.override.error ?? state.dirty.error,
    spriteError: state.sprite.error,
    lastObservedAt: times.length > 0 ? Math.min(...times) : null,
    baseObservedAt: baseTimes.length > 0 ? Math.min(...baseTimes) : null,
    spriteObservedAt: state.sprite.observedAt,
    sourceObservedAt,
    sourceErrors,
    sourceGenerations,
    stale: Object.values(sourceErrors).some((e) => e !== null),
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
let diagnosticsSubscriptions: Array<() => void> = [];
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
      } else if (result.sources) {
        for (const [source, observation] of Object.entries(result.sources)) {
          if (observation.status !== "available") {
            console.warn(
              `[useProblems] ${source} validation unavailable:`,
              observation.error,
            );
          }
        }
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

/**
 * Fold the three settled shared diagnostics observations into the sprite
 * slice (TASK-721). The shared store owns the single-flight reads, event/
 * revision invalidation and the slow fallback; this callback only maps a
 * completed shared observation through the same `useProblems` transition
 * as the base aggregator, with the shared sprite generation counter so a
 * late base pass cannot overwrite a newer shared observation.
 */
function syncSpriteFromShared(): void {
  const observations = settledSpriteObservations();
  if (!observations) return;
  const result = spriteIssuesResultFromObservations(
    observations,
    nextSpriteDiagnosticsGeneration(),
  );
  storeState = applySpriteObservation(storeState, result, Date.now());
  if (result.status !== "available") {
    console.warn("[useProblems] sprite diagnostics unavailable:", result.error);
  }
  recompute();
}

function startSharedDiagnostics(): void {
  if (diagnosticsSubscriptions.length > 0) return;
  diagnosticsSubscriptions = DIAGNOSTICS_CAPABILITIES.map((capability) =>
    subscribeDiagnostics(capability, syncSpriteFromShared),
  );
}

function stopSharedDiagnostics(): void {
  const subscriptions = diagnosticsSubscriptions;
  diagnosticsSubscriptions = [];
  for (const unsubscribe of subscriptions) unsubscribe();
}

function ensureStarted(): void {
  if (started) return;
  started = true;
  // TASK-721: subscribe all three sprite capabilities to the shared
  // observation. Mount attaches its scene listener + 5s slow fallback;
  // the last unsubscribe removes them (BottomDock keeps the store alive
  // while mounted so the badge stays fresh when the Problems tab is not
  // open).
  startSharedDiagnostics();
  // Cache from a previous mount in the same session/revision may already
  // be settled; otherwise the subscription callback applies on settle.
  syncSpriteFromShared();
  void fetchBase();
}

function stopStarted(): void {
  if (!started) return;
  started = false;
  stopSharedDiagnostics();
}

/** Re-run the base validation fetch (panel mount / manual refresh). */
export function refreshProblems(): Promise<void> {
  if (listeners.size > 0) ensureStarted();
  return fetchBase();
}

function subscribe(listener: () => void): () => void {
  ensureStarted();
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) stopStarted();
  };
}

function getSnapshot(): ProblemsSnapshot {
  return snapshot;
}

export function useProblems(): ProblemsSnapshot {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
