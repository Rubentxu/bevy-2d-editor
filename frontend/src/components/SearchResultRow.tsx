/**
 * SearchResultRow — shared row component for Global Search and Command Palette.
 * Renders a single search result with type icon, label, path, and an
 * optional action affordance.
 *
 * Used by:
 * - SearchTab (global search results)
 * - CommandPalette (command history / filtered commands)
 */

import type { GlobalSearchResult } from "../hooks/useGlobalSearch";

const TYPE_ICONS: Record<GlobalSearchResult["type"], string> = {
  scene: "🎬",
  entity: "🧩",
  "scene-asset": "🎨",
  "logic-graph": "🔗",
  "source-file": "📄",
  "asset-file": "🖼️",
  schema: "📋",
  "validation-issue": "⚠️",
  command: "⚙️",
};

interface SearchResultRowProps {
  result: GlobalSearchResult;
  isFocused?: boolean;
  /** Called when the row is clicked. */
  onClick?: (result: GlobalSearchResult) => void;
  /** Called when the user activates the row (Enter key / double-click). */
  onActivate?: (result: GlobalSearchResult) => void;
  testId?: string;
  /**
   * TASK-759 (AC1): the destination is currently unavailable. The
   * row stays discoverable (button role, `aria-disabled`, reason
   * carried in the path line) but activation is inert and it
   * leaves the Tab order. Absent = available (previous behaviour).
   */
  unavailable?: boolean;
}

export default function SearchResultRow({
  result,
  isFocused = false,
  onClick,
  onActivate,
  testId,
  unavailable = false,
}: SearchResultRowProps) {
  const icon = TYPE_ICONS[result.type] ?? "📌";

  const handleClick = () => {
    if (unavailable) return;
    onClick?.(result);
  };
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      if (unavailable) return;
      onActivate?.(result);
    }
  };

  return (
    <li
      className={`search-result-row${isFocused ? " search-result-row--focused" : ""}${unavailable ? " search-result-row--unavailable" : ""}`}
      data-testid={testId ?? `search-result-row-${result.type}-${result.id}`}
      role={onClick || unavailable ? "button" : undefined}
      aria-disabled={unavailable || undefined}
      tabIndex={unavailable ? -1 : onClick ? 0 : undefined}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
    >
      {/* No aria-selected (TASK-42): role="button"/listitem does not
          allow it (axe aria-allowed-attr critical); the focused state
          is conveyed by DOM focus and the --focused class. */}
      <span className="search-result-row__icon" aria-hidden="true">
        {icon}
      </span>
      <span className="search-result-row__body">
        <span className="search-result-row__label">{result.label}</span>
        <span className="search-result-row__path">{result.path}</span>
      </span>
      {result.type === "command" && (
        <span className="search-result-row__badge">command</span>
      )}
    </li>
  );
}
