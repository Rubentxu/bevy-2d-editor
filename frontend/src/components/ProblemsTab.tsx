import { useEffect, useMemo } from "react";
import { refreshProblems, useProblems } from "../hooks/useProblems";
import type { ValidationIssue } from "../services/validation-center";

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
 */
export default function ProblemsTab() {
  const { issues, loading, error } = useProblems();

  useEffect(() => {
    void refreshProblems();
  }, []);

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
      ) : error && issues.length === 0 ? (
        // TASK-343 seam: the store surfaces the base-fetch failure so it
        // never reads as a false "healthy" empty list.
        <p className="bottom-dock-empty" role="alert">
          Could not load validation issues: {error}
        </p>
      ) : issues.length === 0 ? (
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
                    <code>{issue.code}</code>
                    <span>{issue.message}</span>
                  </li>
                ))}
              </ul>
            </section>
          ) : null,
        )
      )}
    </section>
  );
}
