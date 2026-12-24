/**
 * useSessionOutput — durable session-output history for the Output tab
 * (TASK-341).
 *
 * Decision (from the code, not a placeholder): the editor already
 * produces useful, human-filtered session output — every toast raised
 * through `ToastProvider.addToast` (save/load outcomes in
 * useSceneHandlers, rename/duplicate/delete/place failures in
 * ProjectAssetBrowser, engine-init failures in App, …) — plus the
 * asset import/export outcomes that ProjectAssetBrowser surfaces as
 * inline alerts. Those messages were transient: a toast auto-dismisses
 * after 5s and the alert unmounts with its panel. This store retains
 * that same existing stream for the session so Output is its durable
 * home. It deliberately does NOT reuse the Console tab source
 * (`useConsole` captures every `console.*` call, including engine
 * noise) — TASK-367 owns quieting the console default; Output must
 * not become a second drawer of engine logs.
 *
 * `recordSessionOutput` is called by `ToastProvider.addToast` (the
 * single producer of the toast queue) and by the import/export alert
 * sites in ProjectAssetBrowser alongside their existing alert, so the
 * entries are the exact messages the user already saw — no new
 * telemetry is invented here.
 */
import { useCallback, useSyncExternalStore } from "react";
import type { ToastSeverity } from "./useToasts";

export interface SessionOutputEntry {
  id: number;
  ts: number;
  severity: ToastSeverity;
  message: string;
}

const MAX_ENTRIES = 200;

let entries: SessionOutputEntry[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

function emit(): void {
  listeners.forEach((listener) => listener());
}

export function recordSessionOutput(
  message: string,
  severity: ToastSeverity,
): void {
  entries = [
    ...entries,
    { id: nextId++, ts: Date.now(), severity, message },
  ].slice(-MAX_ENTRIES);
  emit();
}

function clearSessionOutput(): void {
  entries = [];
  emit();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): SessionOutputEntry[] {
  return entries;
}

export function useSessionOutput() {
  const sessionEntries = useSyncExternalStore(
    subscribe,
    getSnapshot,
    getSnapshot,
  );
  const clear = useCallback(() => clearSessionOutput(), []);
  return { entries: sessionEntries, clear };
}
