import { useEffect, useMemo, useRef, useState } from "react";
import {
  isTechnicalConsoleEntry,
  useConsole,
  type ConsoleLevel,
} from "../hooks/useConsole";

const LEVEL_ICONS: Record<ConsoleLevel, string> = {
  log: "›",
  info: "ℹ",
  warn: "⚠",
  error: "⛔",
};

/**
 * TASK-367: the Console tab opens on editor warnings and errors only.
 * Engine tracing lines (bevy_render/wgpu INFO/WARN), bridge/editor-core
 * boot progress and other informational lines are classified as
 * technical detail in `useConsole` and hidden by default — counted in
 * the filter note and revealed in one click — so a clean boot reads
 * clean here while Problems (validation, TASK-343) and Output
 * (session action outcomes, TASK-341) keep their own honest scopes.
 * Nothing is dropped: the full capture stays in the store.
 */
export default function ConsoleTab() {
  const { entries, clear } = useConsole();
  const [showTechnical, setShowTechnical] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);
  const shouldAutoScrollRef = useRef(true);

  const { visibleEntries, technicalCount } = useMemo(() => {
    if (showTechnical) {
      return { visibleEntries: entries, technicalCount: 0 };
    }
    const visible: typeof entries = [];
    let hidden = 0;
    for (const entry of entries) {
      if (isTechnicalConsoleEntry(entry.level, entry.message)) hidden += 1;
      else visible.push(entry);
    }
    return { visibleEntries: visible, technicalCount: hidden };
  }, [entries, showTechnical]);

  useEffect(() => {
    const list = listRef.current;
    if (list && shouldAutoScrollRef.current) {
      list.scrollTop = list.scrollHeight;
    }
  }, [visibleEntries]);

  const handleScroll = () => {
    const list = listRef.current;
    if (!list) return;
    shouldAutoScrollRef.current =
      list.scrollHeight - list.scrollTop - list.clientHeight < 24;
  };

  return (
    <section className="console-tab" data-testid="bottom-tabpanel-console">
      <div className="console-tab-toolbar">
        <p className="console-filter-note" data-testid="console-filter-note">
          {showTechnical
            ? "Showing all lines, including technical detail (engine and bridge logs)."
            : technicalCount > 0
              ? `Showing editor warnings and errors. ${technicalCount} technical line${technicalCount === 1 ? "" : "s"} hidden.`
              : "Showing editor warnings and errors."}
        </p>
        <button
          className="bottom-dock-clear"
          type="button"
          data-testid="console-show-technical"
          aria-pressed={showTechnical}
          onClick={() => setShowTechnical((v) => !v)}
        >
          {showTechnical
            ? "Hide technical detail"
            : `Show technical detail${technicalCount > 0 ? ` (${technicalCount})` : ""}`}
        </button>
        <button className="bottom-dock-clear" type="button" onClick={clear}>
          Clear
        </button>
      </div>
      <div className="console-list" ref={listRef} onScroll={handleScroll}>
        {visibleEntries.length === 0 ? (
          <p className="bottom-dock-empty">
            {entries.length === 0
              ? "Console output will appear here."
              : "No editor warnings or errors."}
          </p>
        ) : (
          visibleEntries.map((entry) => (
            <div
              className={`console-entry console-entry-${entry.level}`}
              data-testid="console-entry"
              data-level={entry.level}
              key={entry.id}
            >
              <time dateTime={new Date(entry.ts).toISOString()}>
                {new Date(entry.ts).toLocaleTimeString()}
              </time>
              <span className="console-entry-icon" aria-label={entry.level}>
                {LEVEL_ICONS[entry.level]}
              </span>
              <span className="console-entry-message">{entry.message}</span>
              {/* TASK-787 AC3: every console line is a copiable
                  diagnostic, even one with no resolvable resource. */}
              <button
                className="bottom-dock-clear"
                type="button"
                data-testid="console-entry-copy"
                aria-label={`Copy console entry: ${entry.message}`}
                onClick={() => {
                  void navigator.clipboard
                    ?.writeText(entry.message)
                    .catch(() => undefined);
                }}
              >
                Copy
              </button>
            </div>
          ))
        )}
      </div>
    </section>
  );
}
