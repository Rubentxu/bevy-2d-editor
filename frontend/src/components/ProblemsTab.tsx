import { useEffect, useMemo, useState } from "react";
import { refreshProblems, useProblems } from "../hooks/useProblems";
import {
  requestValidationFocus,
  type ValidationIssue,
} from "../services/validation-center";

const SEVERITIES: ValidationIssue["severity"][] = ["error", "warning", "info"];
const SEVERITY_LABELS: Record<ValidationIssue["severity"], string> = {
  error: "Errors",
  warning: "Warnings",
  info: "Info",
};
const SEVERITY_ICONS: Record<ValidationIssue["severity"], string> = {
  error: "⛔",
  warning: "⚠",
  info: "ℹ",
};

/**
 * TASK-341: the issue list comes from the shared `useProblems` store —
 * the same snapshot BottomDock's Problems badge counts, so badge and
 * list cannot disagree. Mounting the panel re-runs the base validation
 * fetch, as the former panel-local fetch did.
 *
 * TASK-343: a failed base fetch renders an error state with a retry
 * action — never the "No problems found." clean message, which shows
 * only after a successful load with an empty list. Each issue links to
 * its own detail in the Validation Center (by stable issue id, through
 * the existing `__navigateToValidationIssue` /
 * `__openValidationCenter` bridges plus the focus event), instead of
 * duplicating a divergent presentation of the same `getAllValidationIssues`
 * composition. The visible code/message are the issue's own fields — the
 * same strings ValidationCenter renders for that id.
 */
export default function ProblemsTab() {
  const { issues, loading, error } = useProblems();
  const [retrying, setRetrying] = useState(false);

  useEffect(() => {
    void refreshProblems();
  }, []);

  const retry = async () => {
    setRetrying(true);
    try {
      await refreshProblems();
    } finally {
      setRetrying(false);
    }
  };

  const openIssueInValidationCenter = (issue: ValidationIssue) => {
    const w = window as unknown as Record<string, unknown>;
    const navigate = w.__navigateToValidationIssue;
    if (typeof navigate === "function") {
      (navigate as (issueId: string) => void)(issue.id);
    }
    requestValidationFocus(issue);
    const open = w.__openValidationCenter;
    if (typeof open === "function") (open as () => void)();
  };

  const grouped = useMemo(
    () =>
      SEVERITIES.map((severity) => ({
        severity,
        issues: issues.filter((issue) => issue.severity === severity),
      })),
    [issues],
  );

  return (
    <section className="problems-tab" data-testid="bottom-tabpanel-problems">
      {loading ? (
        <p className="bottom-dock-empty">Loading validation issues…</p>
      ) : (
        <>
          {error && (
            <div
              className="problems-error"
              data-testid="problems-error"
              role="alert"
            >
              <p>Could not load validation issues: {error}</p>
              <button
                type="button"
                className="problems-retry-btn"
                data-testid="problems-retry-btn"
                onClick={() => void retry()}
                disabled={retrying}
              >
                {retrying ? "Retrying…" : "Retry"}
              </button>
            </div>
          )}
          {!error && issues.length === 0 ? (
            <p className="bottom-dock-empty">No problems found.</p>
          ) : (
            grouped.map(({ severity, issues: severityIssues }) =>
              severityIssues.length > 0 ? (
                <section className="problems-group" key={severity}>
                  <h3>
                    {SEVERITY_ICONS[severity]} {SEVERITY_LABELS[severity]}
                    <span className="bottom-dock-badge">
                      {severityIssues.length}
                    </span>
                  </h3>
                  <ul>
                    {severityIssues.map((issue) => (
                      <li key={issue.id}>
                        <button
                          type="button"
                          className="problems-issue-link"
                          data-testid={`problems-issue-${issue.id}`}
                          onClick={() => openIssueInValidationCenter(issue)}
                          title="Open this issue in the Validation Center"
                        >
                          <code>{issue.code}</code>
                          <span>{issue.message}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ) : null,
            )
          )}
        </>
      )}
    </section>
  );
}
