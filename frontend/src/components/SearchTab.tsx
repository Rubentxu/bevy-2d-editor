import { useEffect, useState } from "react";
import {
  executeGlobalSearchResult,
  useGlobalSearch,
  type GlobalSearchResult,
} from "../hooks/useGlobalSearch";
import SearchResultRow from "./SearchResultRow";
import type { NavigationTarget } from "../types/navigation";
import { useToastsOptional } from "../hooks/useToasts";

const DEBOUNCE_MS = 150;

/**
 * Phase B — Global Search tab with actionable results (PR2 T2.5).
 *
 * A debounced input drives `useGlobalSearch().search`; the hook returns
 * ranked results from the in-memory index of scenes, scene assets, source
 * files, asset files, entities, and commands.
 *
 * Click handlers are fully wired (spec §3 `global-search`):
 * - scene         → switch to the scene
 * - entity        → focus the entity in the inspector (future)
 * - scene-asset   → open the asset
 * - source-file   → navigate to source file in code editor
 * - asset-file    → open asset file (external)
 * - command       → execute command
 */
interface SearchTabProps {
  /** Wired to App.tsx pendingNavigation → CodeEditor navigationTarget. */
  onSourceNavigate?: (target: NavigationTarget) => void;
}

export default function SearchTab({ onSourceNavigate }: SearchTabProps) {
  const { addToast } = useToastsOptional();
  const [query, setQuery] = useState("");
  const [focusedIdx, setFocusedIdx] = useState(-1);
  const {
    results,
    loading,
    search,
    setCommandResults,
    assetFilesStale,
    assetFilesError,
  } = useGlobalSearch();

  // CRITICAL ISSUE 2: Initialize command results from the command palette.
  // This effect runs once on mount to populate command search results.
  useEffect(() => {
    const items = (window as any).__getCommandPaletteItems?.() ?? [];
    const commandResults: GlobalSearchResult[] = items.map(
      (item: {
        id: string;
        label: string;
        shortcut?: string;
        group: string;
      }) => ({
        type: "command" as const,
        id: item.id,
        label: item.label,
        path: `${item.group} · ${item.shortcut ?? ""}`.trim(),
        onClick: () => (window as any).__executeCommand?.(item.id),
      }),
    );
    setCommandResults(commandResults);
  }, [setCommandResults]);

  useEffect(() => {
    const handle = setTimeout(() => {
      void search(query);
    }, DEBOUNCE_MS);
    return () => clearTimeout(handle);
  }, [query, search]);

  // Reset focused index when results change.
  useEffect(() => {
    setFocusedIdx(-1);
  }, [results]);

  // TASK-95: per-kind execution moved to the shared
  // executeGlobalSearchResult so the command palette runs global
  // results through the same route (navigation failures still
  // surface via the toast queue, TASK-84 pattern).
  const handleResultAction = (result: GlobalSearchResult) =>
    executeGlobalSearchResult(result, {
      onSourceNavigate,
      onError: (message) => addToast(message, "error"),
    });

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setFocusedIdx((i) => Math.min(i + 1, results.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setFocusedIdx((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter" && focusedIdx >= 0) {
      e.preventDefault();
      void handleResultAction(results[focusedIdx]);
    }
  };

  return (
    <section
      className="search-tab"
      data-testid="bottom-tabpanel-search"
      aria-label="Global search"
      onKeyDown={handleKeyDown}
    >
      <input
        className="bottom-dock-search-input"
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Search scenes, assets, source files…"
        aria-label="Global search"
        data-testid="global-search-input"
        autoFocus
      />
      {(assetFilesError || assetFilesStale) && (
        <p
          className="bottom-dock-empty"
          role="status"
          data-testid="global-search-asset-files-stale"
        >
          {assetFilesError
            ? `Asset file index may be out of date: ${assetFilesError}${
                assetFilesStale ? " (showing previous list)" : ""
              }`
            : "Asset file index is refreshing…"}
        </p>
      )}
      {loading ? (
        <p className="bottom-dock-empty" data-testid="global-search-loading">
          Searching…
        </p>
      ) : query.length === 0 ? (
        <p className="bottom-dock-empty" data-testid="global-search-helper">
          Type to search scenes, scene assets, source files, asset files,
          entities, and commands.
        </p>
      ) : results.length === 0 ? (
        <p className="bottom-dock-empty" data-testid="global-search-empty">
          No results for "{query}".
        </p>
      ) : (
        <ul
          className="bottom-dock-results"
          data-testid="global-search-results"
          role="listbox"
          aria-label="Search results"
        >
          {results.map((result, idx) => (
            <SearchResultRow
              key={`${result.type}:${result.id}`}
              result={result}
              isFocused={idx === focusedIdx}
              onClick={() => void handleResultAction(result)}
              onActivate={() => void handleResultAction(result)}
              testId={`global-search-result-${result.type}-${result.id}`}
            />
          ))}
        </ul>
      )}
    </section>
  );
}
