import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import SearchResultRow from "./SearchResultRow";
import {
  executeGlobalSearchResult,
  useGlobalSearch,
  type GlobalSearchResult,
  type GlobalSearchResultType,
} from "../hooks/useGlobalSearch";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import { useToastsOptional } from "../hooks/useToasts";
import type { NavigationTarget } from "../types/navigation";

export type CommandGroup =
  "File" | "Edit" | "View" | "Play" | "Assets" | "Help";

export interface PaletteCommand {
  id: string;
  label: string;
  shortcut?: string;
  group: CommandGroup;
  action: () => void;
  /**
   * TASK-95: command stays in the catalog (the __executeCommand seam
   * still resolves it) but the palette and Global Search must not
   * offer it — its surface cannot mount where the user would run it.
   */
  paletteHidden?: boolean;
}

interface Props {
  commands: PaletteCommand[];
  onClose: () => void;
  /** Source-file navigation, same channel SearchTab receives (TASK-95). */
  onSourceNavigate?: (target: NavigationTarget) => void;
}

const MAX_COMMANDS = 20;
const MAX_RESULTS = 20;
const DEBOUNCE_MS = 150;

const GROUP_ORDER: CommandGroup[] = [
  "File",
  "Edit",
  "View",
  "Assets",
  "Play",
  "Help",
];

const RESULT_GROUP_ORDER: { label: string; types: GlobalSearchResultType[] }[] =
  [
    { label: "Entities", types: ["entity"] },
    { label: "Files", types: ["source-file", "asset-file"] },
    { label: "Scenes", types: ["scene"] },
    { label: "Scene Assets", types: ["scene-asset"] },
    { label: "Logic Graphs", types: ["logic-graph"] },
    { label: "Schemas", types: ["schema"] },
    { label: "Validation", types: ["validation-issue"] },
  ];

type PaletteEntry =
  | { kind: "command"; cmd: PaletteCommand }
  | { kind: "result"; result: GlobalSearchResult };

type DisplayRow =
  | { kind: "group"; label: string }
  | { kind: "entry"; entry: PaletteEntry; flatIdx: number };

/**
 * Phase 3.2 — Command Palette (Ctrl/Cmd+K), TASK-95 extension.
 *
 * Centered modal: the search input ranks commands (as before) and,
 * through the shared useGlobalSearch index, also finds entities and
 * files exactly like the Global Search tab; executing a global
 * result runs the same executeGlobalSearchResult route SearchTab
 * uses. Enter executes the focused entry, ArrowUp/ArrowDown navigate.
 *
 * Escape (and focus restore) follow the shared useDialogKeyboard
 * contract (TASK-42/90): the opener element is captured at mount
 * and refocused on unmount, Escape closes from anywhere in the
 * dialog, and Tab is trapped — instead of stranding focus on
 * <body> when the palette unmounted.
 */
export default function CommandPalette({
  commands,
  onClose,
  onSourceNavigate,
}: Props) {
  const { addToast } = useToastsOptional();
  const [query, setQuery] = useState("");
  const [focusIdx, setFocusIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  // TASK-95 (F5): Escape handling + opener focus restore via the
  // shared dialog hook, hook used as-is (no changes needed there).
  const { ref: overlayRef, onKeyDown: dialogOnKeyDown } =
    useDialogKeyboard(onClose);

  // TASK-130 (F8): never strand focus on <body> when the palette
  // closes (TASK-114 pattern: restore to an observable invoker,
  // never BODY). useDialogKeyboard already restores the opener it
  // captured at mount, but that fails when the opener was <body>
  // itself (palette opened via Ctrl+K with nothing focused) or
  // when the captured node was replaced while the palette was
  // open (re-queried below by data-testid). The check runs one
  // frame after unmount — when the palette input's removal has
  // settled focus — and only steps in if focus was actually lost
  // to <body>: it re-resolves the invoker (same node, else a fresh
  // node with the same data-testid) and falls back to the menubar
  // search button, the palette's own invoker. It never steals
  // focus from a modal dialog that took over, nor from an element
  // the user focused in the meantime.
  useLayoutEffect(() => {
    const captured = document.activeElement;
    const rawTestId =
      captured instanceof HTMLElement
        ? captured.getAttribute("data-testid")
        : null;
    const capturedTestId =
      rawTestId && /^[A-Za-z0-9_-]+$/.test(rawTestId) ? rawTestId : null;
    return () => {
      requestAnimationFrame(() => {
        if (document.querySelector('[role="dialog"][aria-modal="true"]')) {
          return;
        }
        const active = document.activeElement;
        if (active && active !== document.body && active.isConnected) {
          return;
        }
        const reresolved = capturedTestId
          ? document.querySelector<HTMLElement>(
              `[data-testid="${capturedTestId}"]`,
            )
          : null;
        const target =
          (captured instanceof HTMLElement &&
          captured.isConnected &&
          captured !== document.body
            ? captured
            : null) ??
          reresolved ??
          document.querySelector<HTMLElement>(".menubar-search-button");
        target?.focus();
      });
    };
  }, []);

  // TASK-95 (F4): global index (entities/files/scenes/…) for the
  // same query, debounced like SearchTab. Command results stay
  // local (the ranked command list below), so hook command results
  // are filtered out defensively.
  const {
    results: globalResults,
    loading,
    search,
    assetFilesStale,
    assetFilesError,
  } = useGlobalSearch();
  useEffect(() => {
    const handle = setTimeout(() => {
      void search(query);
    }, DEBOUNCE_MS);
    return () => clearTimeout(handle);
  }, [query, search]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const rankedCommands = useMemo(() => {
    const offered = commands.filter((c) => !c.paletteHidden);
    const q = query.trim().toLowerCase();
    if (!q) {
      return offered.map((c, idx) => ({ cmd: c, score: idx }));
    }
    const scored = offered.map((c) => {
      const label = c.label.toLowerCase();
      let score = 0;
      if (label === q) score = 100;
      else if (label.startsWith(q)) score = 50;
      else if (label.includes(q)) score = 25;
      else if (c.group.toLowerCase().includes(q)) score = 5;
      return { cmd: c, score };
    });
    return scored.filter((s) => s.score > 0).sort((a, b) => b.score - a.score);
  }, [commands, query]);

  const visibleResults = useMemo(
    () =>
      globalResults.filter((r) => r.type !== "command").slice(0, MAX_RESULTS),
    [globalResults],
  );

  // Display rows: commands grouped as before, then global results
  // grouped by kind. flatIdx is the keyboard-focus index.
  const display = useMemo(() => {
    const rows: DisplayRow[] = [];
    let flatIdx = 0;

    const commandsByGroup = new Map<CommandGroup, PaletteCommand[]>();
    for (const g of GROUP_ORDER) commandsByGroup.set(g, []);
    for (const { cmd } of rankedCommands.slice(0, MAX_COMMANDS)) {
      commandsByGroup.get(cmd.group)?.push(cmd);
    }
    for (const g of GROUP_ORDER) {
      const list = commandsByGroup.get(g) ?? [];
      if (list.length === 0) continue;
      rows.push({ kind: "group", label: g });
      for (const cmd of list) {
        rows.push({ kind: "entry", entry: { kind: "command", cmd }, flatIdx });
        flatIdx += 1;
      }
    }

    for (const group of RESULT_GROUP_ORDER) {
      const list = visibleResults.filter((r) => group.types.includes(r.type));
      if (list.length === 0) continue;
      rows.push({ kind: "group", label: group.label });
      for (const result of list) {
        rows.push({
          kind: "entry",
          entry: { kind: "result", result },
          flatIdx,
        });
        flatIdx += 1;
      }
    }

    const entries = rows
      .filter(
        (r): r is Extract<DisplayRow, { kind: "entry" }> => r.kind === "entry",
      )
      .map((r) => r.entry);
    return { rows, entries };
  }, [rankedCommands, visibleResults]);

  // Reset focus when the entry list shape changes under it.
  useEffect(() => {
    setFocusIdx((idx) => (idx >= display.entries.length ? 0 : idx));
  }, [display.entries.length]);

  const runEntry = (entry: PaletteEntry) => {
    onClose();
    // Defer so the modal can unmount before the action fires.
    setTimeout(() => {
      if (entry.kind === "command") {
        entry.cmd.action();
      } else {
        void executeGlobalSearchResult(entry.result, {
          onSourceNavigate,
          onError: (message) => addToast(message, "error"),
        });
      }
    }, 0);
  };

  // Single handler on the overlay: events from the input and rows
  // bubble here (rows get no onActivate, so Enter fires once).
  // Anything that is not palette navigation (Escape, Tab) is owned
  // by useDialogKeyboard.
  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (display.entries.length === 0) return;
      setFocusIdx((idx) => (idx + 1) % display.entries.length);
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      if (display.entries.length === 0) return;
      setFocusIdx(
        (idx) => (idx - 1 + display.entries.length) % display.entries.length,
      );
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const choice = display.entries[focusIdx];
      if (choice) runEntry(choice);
      return;
    }
    dialogOnKeyDown(e);
  };

  const isEmpty = display.entries.length === 0;

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay command-palette-overlay"
      data-testid="command-palette"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog command-palette-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
      >
        <input
          ref={inputRef}
          type="text"
          className="command-palette-input"
          data-testid="command-palette-input"
          placeholder="Type a command or search…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          autoComplete="off"
          spellCheck={false}
        />
        {(assetFilesError || assetFilesStale) && (
          <div
            className="command-palette-empty"
            role="status"
            data-testid="command-palette-asset-files-stale"
          >
            {assetFilesError
              ? `Asset file index may be out of date: ${assetFilesError}${
                  assetFilesStale ? " (showing previous list)" : ""
                }`
              : "Asset file index is refreshing…"}
          </div>
        )}
        <div
          className="command-palette-list"
          data-testid="command-palette-list"
        >
          {loading && isEmpty ? (
            <div
              className="command-palette-empty"
              data-testid="command-palette-searching"
            >
              Searching…
            </div>
          ) : isEmpty ? (
            <div
              className="command-palette-empty"
              data-testid="command-palette-empty"
            >
              No matching commands or results.
            </div>
          ) : (
            display.rows.map((row, rowIdx) => {
              if (row.kind === "group") {
                return (
                  <div
                    key={`group-${row.label}-${rowIdx}`}
                    className="command-palette-group-label"
                  >
                    {row.label}
                  </div>
                );
              }
              const { entry } = row;
              const isFocused = row.flatIdx === focusIdx;
              if (entry.kind === "command") {
                const cmdAsResult: GlobalSearchResult = {
                  type: "command",
                  id: entry.cmd.id,
                  label: entry.cmd.label,
                  path: entry.cmd.shortcut
                    ? `${entry.cmd.group} · ${entry.cmd.shortcut}`
                    : entry.cmd.group,
                };
                return (
                  <SearchResultRow
                    key={entry.cmd.id}
                    result={cmdAsResult}
                    isFocused={isFocused}
                    onClick={() => runEntry(entry)}
                    testId={`command-palette-item-${entry.cmd.id}`}
                  />
                );
              }
              return (
                <SearchResultRow
                  key={`${entry.result.type}:${entry.result.id}`}
                  result={entry.result}
                  isFocused={isFocused}
                  onClick={() => runEntry(entry)}
                  testId={`command-palette-result-${entry.result.type}-${entry.result.id}`}
                />
              );
            })
          )}
        </div>
        <div className="command-palette-footer">
          <span>↑↓ navigate</span>
          <span>↵ execute</span>
          <span>Esc close</span>
        </div>
      </div>
    </div>
  );
}
