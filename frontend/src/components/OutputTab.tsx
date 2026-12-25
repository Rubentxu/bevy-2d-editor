/**
 * OutputTab — durable home of useful session output (TASK-341).
 *
 * Renders the session-output history fed by the existing toast stream
 * (`ToastProvider.addToast` via `recordSessionOutput`, plus the
 * ProjectAssetBrowser import/export alerts). See
 * `hooks/useSessionOutput.ts` for why this source — and not the
 * `useConsole` engine-log capture — is the real one.
 */
import { useSessionOutput } from "../hooks/useSessionOutput";
import type { ToastSeverity } from "../hooks/useToasts";

const SEVERITY_ICONS: Record<ToastSeverity, string> = {
  success: "✓",
  warning: "⚠",
  error: "✗",
  info: "ℹ",
};

export default function OutputTab() {
  const { entries, clear } = useSessionOutput();

  return (
    <section
      className="output-tab session-output-tab"
      data-testid="bottom-tabpanel-output"
    >
      <button
        className="bottom-dock-clear"
        type="button"
        onClick={clear}
        data-testid="session-output-clear"
      >
        Clear
      </button>
      <div className="session-output-list">
        {entries.length === 0 ? (
          <p className="bottom-dock-empty">
            No session operations yet. Completed operations (saves, loads,
            imports, exports) will appear here.
          </p>
        ) : (
          entries.map((entry) => (
            <div
              className={`console-entry console-entry-${entry.severity}`}
              key={entry.id}
              data-testid="session-output-entry"
            >
              <time dateTime={new Date(entry.ts).toISOString()}>
                {new Date(entry.ts).toLocaleTimeString()}
              </time>
              <span className="console-entry-icon" aria-label={entry.severity}>
                {SEVERITY_ICONS[entry.severity]}
              </span>
              <span className="console-entry-message">{entry.message}</span>
            </div>
          ))
        )}
      </div>
    </section>
  );
}
