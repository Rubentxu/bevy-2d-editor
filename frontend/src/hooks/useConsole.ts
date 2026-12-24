import { useCallback, useEffect, useSyncExternalStore } from "react";

export type ConsoleLevel = "log" | "info" | "warn" | "error";

export interface ConsoleEntry {
  id: number;
  ts: number;
  level: ConsoleLevel;
  message: string;
}

const MAX_ENTRIES = 500;

let entries: ConsoleEntry[] = [];
let nextId = 1;
let patched = false;
const listeners = new Set<() => void>();
const originalConsole: Partial<
  Record<ConsoleLevel, (...args: unknown[]) => void>
> = {};

function emit(): void {
  listeners.forEach((listener) => listener());
}

function formatArgument(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.stack ?? value.message;
  try {
    const serialized = JSON.stringify(value);
    return serialized ?? String(value);
  } catch {
    return String(value);
  }
}

/**
 * Shorten absolute Cargo registry paths baked into engine log lines
 * (tracing-wasm prints `meta.file():line`, which on the build machine
 * is like `/home/<user>/.cargo/registry/src/index.crates.io-<hash>/`
 * followed by `bevy_winit-0.20.1/src/system.rs:67`). The crate-relative
 * tail keeps the origin (`file:line`) without exposing the build layout.
 * Only the registry prefix is removed; the message itself is kept.
 */
export function shortenBuildPaths(message: string): string {
  return message.replace(
    /\S*?\.cargo[/\\]registry[/\\]src[/\\][^/\s\\]+[/\\]/g,
    "",
  );
}

function sanitizeMessage(message: string): string {
  // Any %c left at this point had no style argument to consume
  // (direct `add()` callers); drop the token, keep the text.
  return shortenBuildPaths(message).replace(/%c/g, "");
}

/**
 * TASK-367 default-view policy — what the Console tab shows before the
 * user asks for technical detail. Every captured line is classified
 * once, principled by level and origin, never by exact-message match:
 *
 * - Engine tracing lines are technical at any level. They arrive
 *   `%c`-formatted from tracing-wasm; after `formatConsoleArgs` they
 *   read `LEVEL crate-path/file.rs:LINE message` (registry prefixes
 *   already shortened by `shortenBuildPaths`), e.g. the
 *   `INFO bevy_render-…/mod.rs:310 …` / `WARN bevy_core_pipeline-… …`
 *   boot lines. Engine warnings about adapter/driver support are
 *   platform diagnostics, not editor problems — Problems must never
 *   read as contradicting them, so they stay out of the default view.
 * - Bridge progress (`[bridge] …` at log/info, `[editor-core] …`)
 *   is technical: boot chatter from engine-bridge, useful only when
 *   diagnosing startup. Bridge *failures* (warn/error) stay visible.
 * - App informational lines (log/info from editor code) are
 *   technical detail: user-visible action outcomes already surface
 *   as toasts retained in Output (TASK-341), so the raw log twin
 *   would only duplicate them.
 * - What remains visible by default: editor warnings and errors —
 *   the lines a user can act on. Validation-load failures appear
 *   here as `[useProblems] validation unavailable` while Problems
 *   itself shows its TASK-343 error state (same cause, both
 *   surfaces honest); action failures keep their Output twin.
 *
 * Technical lines are never dropped: `ConsoleTab` counts them and
 * reveals them in one click ("Show technical detail").
 */
const ENGINE_TRACING_LINE =
  /^(TRACE|DEBUG|INFO|WARN|ERROR)\s+\S+:\d+\s|^[A-Za-z0-9_.-]+\/src\/\S+\.rs:\d+\s/;

export function isTechnicalConsoleEntry(
  level: ConsoleLevel,
  message: string,
): boolean {
  if (ENGINE_TRACING_LINE.test(message)) return true;
  if (level === "log" || level === "info") return true;
  return false;
}

/**
 * Format captured console arguments the way a browser console would,
 * for display in the Console tab (TASK-136, F7). The Bevy wasm log
 * layer (tracing-wasm, installed by bevy_log's LogPlugin inside
 * DefaultPlugins) emits a `%c`-styled console.log call; joining the
 * raw arguments verbatim leaked the `%c` directives and CSS strings
 * into the tab. Here `%c` consumes (and drops) its style argument,
 * `%s`/`%d`/`%i`/`%f`/`%o`/`%O`/`%j` substitute their argument, `%%`
 * is a literal `%`, and unconsumed trailing arguments are appended —
 * browser semantics. The real console still receives the original
 * arguments untouched (see patchConsole), so DevTools output and log
 * levels are unchanged.
 */
export function formatConsoleArgs(args: unknown[]): string {
  const [first, ...rest] = args;
  if (typeof first !== "string") {
    return sanitizeMessage(args.map(formatArgument).join(" "));
  }
  let argIndex = 0;
  const formatted = first.replace(/%([%csdifjoO])/g, (token, spec: string) => {
    if (spec === "%") return "%";
    if (argIndex >= rest.length) return spec === "c" ? "" : token;
    const arg = rest[argIndex++];
    switch (spec) {
      case "c":
        return "";
      case "s":
      case "o":
      case "O":
      case "j":
        return formatArgument(arg);
      case "d":
      case "i": {
        const n = Number.parseInt(String(arg), 10);
        return Number.isNaN(n) ? "NaN" : String(n);
      }
      case "f": {
        const n = Number.parseFloat(String(arg));
        return Number.isNaN(n) ? "NaN" : String(n);
      }
      default:
        return token;
    }
  });
  const trailing = rest.slice(argIndex).map(formatArgument);
  return sanitizeMessage([formatted, ...trailing].join(" ").trim());
}

function addEntry(level: ConsoleLevel, message: string): void {
  entries = [
    ...entries,
    { id: nextId++, ts: Date.now(), level, message: sanitizeMessage(message) },
  ].slice(-MAX_ENTRIES);
  emit();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): ConsoleEntry[] {
  return entries;
}

function patchConsole(): void {
  if (patched || typeof window === "undefined") return;
  patched = true;

  (["log", "info", "warn", "error"] as ConsoleLevel[]).forEach((level) => {
    const original = console[level].bind(console);
    originalConsole[level] = original;
    console[level] = (...args: unknown[]) => {
      original(...args);
      addEntry(level, formatConsoleArgs(args));
    };
  });
}

export function useConsole() {
  const consoleEntries = useSyncExternalStore(
    subscribe,
    getSnapshot,
    getSnapshot,
  );

  useEffect(() => {
    patchConsole();
  }, []);

  const add = useCallback((level: ConsoleLevel, message: string) => {
    addEntry(level, message);
  }, []);

  const clear = useCallback(() => {
    entries = [];
    emit();
  }, []);

  return { entries: consoleEntries, add, clear };
}
