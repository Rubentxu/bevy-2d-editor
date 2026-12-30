/**
 * useLogicActivation — typed hook for the §6 Logic Activation ring buffer
 * and the legacy logic log state, polled from WASM.
 *
 * Provides:
 * - `events`: the last ≤ 64 `LogicActivationEvent` entries (ring buffer).
 * - `rebuildCause`: the most recent `RebuildCause` (one of 6 variants).
 * - `legacy`: the legacy `LogicLogState` (size/can_undo/can_redo/cursor)
 *   from `get_logic_log_state()`. Kept for backward compatibility with the
 *   RuntimePreviewInspector.
 * - `meta`: incremental-telemetry outcome of the last completed poll cycle
 *   (TASK-429) — distinguishes empty vs ok vs error, flags stale data
 *   preserved after failures, and records the failure cause.
 *
 * The hook returns `{ events, rebuildCause, legacy, meta, refresh }` and is
 * null-safe when WASM is not yet ready (matches useLogicGraph.ts:147-155
 * fallback pattern).
 *
 * TASK-429 (DT-R6-13) incremental consumption, reusing the existing ring
 * and the legacy cursor/size as the change signal instead of re-serializing
 * whole payloads per poll:
 * - Single-flight per consumer: at most one refresh cycle is active;
 *   concurrent `refresh()` calls (manual or timer) coalesce onto it.
 * - Polls are chained (`setTimeout` after completion), never overlapped:
 *   the next cycle starts ≥ pollIntervalMs (≥1 s, TASK-340) after the
 *   previous one finished, so a slow bridge cannot stack up cycles.
 * - Every cycle carries a sequence + mount generation; a response whose
 *   cycle is no longer current (superseded or unmounted) is dropped and
 *   never overwrites newer state nor commits after unmount.
 * - Change detection is field-wise (ring elements, the 4 legacy fields
 *   incl. the undo cursor, flat cause fields) — no `JSON.stringify` of
 *   previous or next payloads per poll. Unchanged payloads keep the
 *   previous references, so polls never re-render idly.
 * - Failures preserve the last known values and surface the cause via
 *   `meta` (status/error/stale) instead of clearing state.
 * Transport parity (measured in the TASK-429 proof): the WASM exports
 * still return the whole ring per call — there is no revision/cursor
 * export for the ring or the cause to key an incremental fetch on, and
 * the ring is capped at 64 small events, so no Rust transport change was
 * adopted; the win is on the JS side (no overlap, no re-serialization).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { getEditorGateway } from "../services/EditorGateway";

// ─── Types mirroring editor-model::RebuildCause ──────────────────────────────

export type RebuildCause =
  | { kind: "user_edit"; command_id: string }
  | { kind: "hot_reload"; file_id: string }
  | { kind: "play_mode_enter" }
  | { kind: "play_mode_exit" }
  | { kind: "scene_switch"; from: string; to: string }
  | { kind: "asset_resync"; asset_ref: string };

// ─── Types mirroring editor-model::logic_activation::LogicActivationEvent ────

export interface LogicActivationEvent {
  node_id: string;
  triggered_at_ms: number;
  payload_summary?: string;
}

// ─── Legacy logic log state (kept for RuntimePreviewInspector compat) ──────

export interface LogicLogState {
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  cursor: number;
}

// ─── TASK-429: per-cycle telemetry outcome ───────────────────────────────────

export type LogicTelemetryStatus = "empty" | "ok" | "error";

export interface LogicTelemetryMeta {
  /**
   * Outcome of the last completed cycle: `error` when ≥1 source failed,
   * else `ok` when any data is present, else `empty` (bridge answered,
   * nothing to show yet — distinct from failure).
   */
  status: LogicTelemetryStatus;
  /** Message of the first source failure of the last completed cycle. */
  error: string | null;
  /** True while preserved last-known data is shown after failed cycles. */
  stale: boolean;
  /** True when ≥1 bridge source was present in the last completed cycle. */
  available: boolean;
  /** Consecutive completed cycles with ≥1 source failure. */
  consecutiveFailures: number;
  /**
   * `Date.now()` of the last fully successful cycle, null before any.
   * Advances silently on clean cycles (never commits by itself); the
   * exposed value catches up at the next significant meta change.
   */
  lastSuccessAtMs: number | null;
}

const INITIAL_META: LogicTelemetryMeta = {
  status: "empty",
  error: null,
  stale: false,
  available: false,
  consecutiveFailures: 0,
  lastSuccessAtMs: null,
};

interface UseLogicActivationOptions {
  /** Polling interval in milliseconds (default: 1000, minimum: 1000 — TASK-340: no sub-second bridge polls). */
  pollIntervalMs?: number;
  /**
   * TASK-790: when false, no polling cycle runs (hidden-view pause).
   * The effect stops its timer chain and invalidates in-flight
   * cycles; flipping back to true resumes from a tick. Default true
   * keeps every existing consumer unchanged.
   */
  enabled?: boolean;
}

interface UseLogicActivationResult {
  events: LogicActivationEvent[];
  rebuildCause: RebuildCause | null;
  legacy: LogicLogState | null;
  meta: LogicTelemetryMeta;
  refresh: () => Promise<void>;
}

const EMPTY_EVENTS: LogicActivationEvent[] = [];

// ─── Field-wise equality (no re-serialization per poll) ──────────────────────

/** Element-wise ring comparison: identity of node, timestamp and summary. */
export function logicEventsEqual(
  a: LogicActivationEvent[],
  b: LogicActivationEvent[],
): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const x = a[i];
    const y = b[i];
    if (
      x.node_id !== y.node_id ||
      x.triggered_at_ms !== y.triggered_at_ms ||
      x.payload_summary !== y.payload_summary
    ) {
      return false;
    }
  }
  return true;
}

/** Legacy comparison keyed on the existing size/cursor revision fields. */
export function logicLegacyEqual(
  a: LogicLogState | null,
  b: LogicLogState | null,
): boolean {
  if (a === b) return true;
  if (a === null || b === null) return false;
  return (
    a.size === b.size &&
    a.cursor === b.cursor &&
    a.can_undo === b.can_undo &&
    a.can_redo === b.can_redo
  );
}

/**
 * Cause comparison over its flat internally-tagged fields (`kind` plus the
 * per-variant scalars) — shallow own-key equality, no serialization.
 */
export function logicCauseEqual(
  a: RebuildCause | null,
  b: RebuildCause | null,
): boolean {
  if (a === b) return true;
  if (a === null || b === null) return false;
  const ao = a as unknown as Record<string, unknown>;
  const bo = b as unknown as Record<string, unknown>;
  const ak = Object.keys(ao);
  if (ak.length !== Object.keys(bo).length) return false;
  for (const k of ak) {
    if (ao[k] !== bo[k]) return false;
  }
  return true;
}

/** Significant-field equality: `lastSuccessAtMs` alone never commits. */
function metaEqual(a: LogicTelemetryMeta, b: LogicTelemetryMeta): boolean {
  return (
    a.status === b.status &&
    a.error === b.error &&
    a.stale === b.stale &&
    a.available === b.available &&
    a.consecutiveFailures === b.consecutiveFailures
  );
}

// ─── Per-source fetch outcome ────────────────────────────────────────────────

type SourceOutcome<T> =
  | { present: true; ok: true; value: T }
  | { present: true; ok: false; error: string }
  | { present: false };

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function parseJsonLike<T>(raw: unknown): T {
  return (typeof raw === "string" ? JSON.parse(raw) : raw) as T;
}

/**
 * Hook that polls the §6 logic activation ring + rebuild cause + legacy
 * logic log state, returning typed snapshots.
 *
 * @example
 * const { events, rebuildCause, legacy, meta } = useLogicActivation({ pollIntervalMs: 2000 });
 * if (rebuildCause?.kind === "user_edit") {
 *   console.log("last edit:", rebuildCause.command_id);
 * }
 * if (meta.stale) console.log("telemetry stale:", meta.error);
 */
export function useLogicActivation(
  options: UseLogicActivationOptions = {},
): UseLogicActivationResult {
  // TASK-340: clamp — no caller may poll the WASM bridge below 1 s.
  // The activation ring has no Rust→JS event (the frame callback
  // carries no activation payload), so a ≥1 s degraded poll is the
  // honest cadence for this inspector telemetry.
  const pollIntervalMs = Math.max(1000, options.pollIntervalMs ?? 1000);
  const enabled = options.enabled ?? true;

  const [events, setEvents] = useState<LogicActivationEvent[]>(EMPTY_EVENTS);
  const [rebuildCause, setRebuildCause] = useState<RebuildCause | null>(null);
  const [legacy, setLegacy] = useState<LogicLogState | null>(null);
  const [meta, setMeta] = useState<LogicTelemetryMeta>(INITIAL_META);

  // Mirrors of committed state, read by in-flight cycles to compute the
  // next meta without depending on render timing.
  const dataRef = useRef<{
    events: LogicActivationEvent[];
    rebuildCause: RebuildCause | null;
    legacy: LogicLogState | null;
  }>({ events: EMPTY_EVENTS, rebuildCause: null, legacy: null });
  const metaRef = useRef<LogicTelemetryMeta>(INITIAL_META);

  // TASK-429 concurrency guards: single-flight promise, cycle sequence and
  // mount generation. A cycle may commit only while it is still the latest
  // sequence of the current generation.
  const inFlightRef = useRef<Promise<void> | null>(null);
  const seqRef = useRef(0);
  const genRef = useRef(0);

  const runCycle = useCallback(async (gen: number, seq: number) => {
    // TASK-329: read the gateway bridge registry by import, not window.*.
    const w = getEditorGateway().bridge;

    const fetchCause = async (): Promise<
      SourceOutcome<RebuildCause | null>
    > => {
      if (typeof w?.get_rebuild_cause_wasm !== "function") {
        return { present: false };
      }
      try {
        const raw: unknown = await w.get_rebuild_cause_wasm();
        if (raw == null || raw === "null" || raw === "undefined") {
          return { present: true, ok: true, value: null };
        }
        return {
          present: true,
          ok: true,
          value: parseJsonLike<RebuildCause>(raw),
        };
      } catch (e) {
        return { present: true, ok: false, error: errorMessage(e) };
      }
    };

    const fetchEvents = async (): Promise<
      SourceOutcome<LogicActivationEvent[]>
    > => {
      if (typeof w?.get_logic_activation_events_wasm !== "function") {
        return { present: false };
      }
      try {
        const raw: unknown = await w.get_logic_activation_events_wasm();
        const parsed = parseJsonLike<LogicActivationEvent[]>(raw);
        return {
          present: true,
          ok: true,
          value: Array.isArray(parsed) ? parsed : EMPTY_EVENTS,
        };
      } catch (e) {
        return { present: true, ok: false, error: errorMessage(e) };
      }
    };

    const fetchLegacy = async (): Promise<SourceOutcome<LogicLogState>> => {
      if (typeof w?.get_logic_log_state !== "function") {
        return { present: false };
      }
      try {
        const raw: unknown = await w.get_logic_log_state();
        return {
          present: true,
          ok: true,
          value: parseJsonLike<LogicLogState>(raw),
        };
      } catch (e) {
        return { present: true, ok: false, error: errorMessage(e) };
      }
    };

    const [causeR, eventsR, legacyR] = await Promise.all([
      fetchCause(),
      fetchEvents(),
      fetchLegacy(),
    ]);

    // Superseded (a newer cycle started) or unmounted: drop everything.
    if (genRef.current !== gen || seqRef.current !== seq) return;

    const failures = [causeR, eventsR, legacyR].filter(
      (r) => r.present && !r.ok,
    );
    const firstError =
      failures.length > 0 ? (failures[0] as { error: string }).error : null;
    const available = causeR.present || eventsR.present || legacyR.present;

    // Apply successful sources; failures keep the last known values.
    if (causeR.present && causeR.ok) {
      const next = causeR.value;
      if (!logicCauseEqual(dataRef.current.rebuildCause, next)) {
        dataRef.current.rebuildCause = next;
        setRebuildCause(next);
      }
    }
    if (eventsR.present && eventsR.ok) {
      const next = eventsR.value;
      if (!logicEventsEqual(dataRef.current.events, next)) {
        dataRef.current.events = next;
        setEvents(next);
      }
    }
    if (legacyR.present && legacyR.ok) {
      const next = legacyR.value;
      if (!logicLegacyEqual(dataRef.current.legacy, next)) {
        dataRef.current.legacy = next;
        setLegacy(next);
      }
    }

    const hasData =
      dataRef.current.events.length > 0 ||
      dataRef.current.rebuildCause !== null ||
      dataRef.current.legacy !== null;
    const prev = metaRef.current;
    const nextMeta: LogicTelemetryMeta = {
      status: failures.length > 0 ? "error" : hasData ? "ok" : "empty",
      error: firstError,
      stale: failures.length > 0 && prev.lastSuccessAtMs !== null && hasData,
      available,
      consecutiveFailures:
        failures.length > 0 ? prev.consecutiveFailures + 1 : 0,
      // Refreshed silently below on clean cycles: a bare timestamp change
      // must never re-render by itself (render-avoidance contract).
      lastSuccessAtMs: prev.lastSuccessAtMs,
    };
    if (failures.length === 0) {
      nextMeta.lastSuccessAtMs = Date.now();
    }
    if (!metaEqual(prev, nextMeta)) {
      metaRef.current = nextMeta;
      setMeta(nextMeta);
    } else if (failures.length === 0) {
      // Advance the reference timestamp without committing state; the
      // exposed value catches up at the next significant meta change.
      metaRef.current = nextMeta;
    }
  }, []);

  const refresh = useCallback((): Promise<void> => {
    // TASK-429: one active refresh per consumer — concurrent callers
    // (timer tick or manual) coalesce onto the in-flight cycle.
    if (inFlightRef.current) return inFlightRef.current;
    const gen = genRef.current;
    const seq = ++seqRef.current;
    const p = runCycle(gen, seq);
    inFlightRef.current = p;
    const clear = () => {
      if (inFlightRef.current === p) inFlightRef.current = null;
    };
    void p.then(clear, clear);
    return p;
  }, [runCycle]);

  useEffect(() => {
    // TASK-790: hidden-view pause — invalidate in-flight cycles and
    // start no timer chain while disabled.
    if (!enabled) {
      genRef.current += 1;
      inFlightRef.current = null;
      return;
    }
    const gen = ++genRef.current;
    let timer: number | undefined;
    let stopped = false;

    const tick = async () => {
      await refresh();
      // Chain the next poll only after this cycle completed (TASK-429:
      // no overlapping cycles; ≥1 s cadence between polls preserved).
      if (stopped || genRef.current !== gen) return;
      // TASK-780 (AC3): a degraded bridge must not be polled at the
      // healthy cadence forever — back off exponentially (doubling
      // per consecutive failure, capped at 30 s) while still
      // re-checking periodically so a reconnect is picked up
      // without any user action. Healthy cycles keep the floor.
      const failures = metaRef.current.consecutiveFailures;
      const delay = Math.min(
        pollIntervalMs * 2 ** Math.min(failures, 4),
        30_000,
      );
      timer = window.setTimeout(() => {
        void tick();
      }, delay);
    };
    void tick();

    return () => {
      stopped = true;
      genRef.current++; // invalidate any in-flight cycle
      inFlightRef.current = null;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [pollIntervalMs, refresh, enabled]);

  return { events, rebuildCause, legacy, meta, refresh };
}
