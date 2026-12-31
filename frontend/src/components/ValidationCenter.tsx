import { useEffect, useRef, useState } from "react";
import {
  consumeValidationFocus,
  formatValidationDiagnosticCopy,
  getAllValidationIssues,
  peekValidationFocus,
  rememberValidationFocus,
  resolveValidationIssueTarget,
  VALIDATION_FOCUS_EVENT,
  VALIDATION_NAVIGATE_EVENT,
  type ValidationFocusDetail,
  type ValidationIssue,
  type ValidationNavigateDetail,
} from "../services/validation-center";

interface Props {
  onClose: () => void;
  /** Called when the user requests navigation to the surface owning an issue. */
  onNavigate?: (issue: ValidationIssue) => void;
}

// ── Domain grouping ─────────────────────────────────────────────────────────────

type Domain = ValidationIssue["domain"];

const DOMAIN_LABELS: Record<Domain, string> = {
  scene: "Scene",
  asset: "Asset",
  logic: "Logic",
  code: "Code",
  runtime: "Runtime",
  ai: "AI",
};

const DOMAIN_ORDER: Domain[] = [
  "scene",
  "asset",
  "logic",
  "code",
  "runtime",
  "ai",
];

interface GroupedIssues {
  scene: ValidationIssue[];
  asset: ValidationIssue[];
  logic: ValidationIssue[];
  code: ValidationIssue[];
  runtime: ValidationIssue[];
  ai: ValidationIssue[];
}

function groupByDomain(issues: ValidationIssue[]): GroupedIssues {
  const g: GroupedIssues = {
    scene: [],
    asset: [],
    logic: [],
    code: [],
    runtime: [],
    ai: [],
  };
  for (const issue of issues) {
    const bucket = g[issue.domain];
    if (bucket) {
      bucket.push(issue);
    } else {
      g["runtime"].push(issue);
    }
  }
  return g;
}

// ── Filter state ───────────────────────────────────────────────────────────────

type SeverityFilter = "all" | "error" | "warning" | "info";

function useFilters() {
  const [activeDomains, setActiveDomains] = useState<Set<Domain>>(
    new Set(DOMAIN_ORDER),
  );
  const [severity, setSeverity] = useState<SeverityFilter>("all");

  const toggleDomain = (domain: Domain) => {
    setActiveDomains((prev) => {
      const next = new Set(prev);
      if (next.has(domain)) {
        // Keep at least one domain selected.
        if (next.size > 1) next.delete(domain);
      } else {
        next.add(domain);
      }
      return next;
    });
  };

  const isDomainActive = (d: Domain) => activeDomains.has(d);

  const filteredIssues = (issues: ValidationIssue[]): ValidationIssue[] => {
    return issues.filter(
      (iss) =>
        activeDomains.has(iss.domain) &&
        (severity === "all" || iss.severity === severity),
    );
  };

  return {
    activeDomains,
    severity,
    setSeverity,
    toggleDomain,
    isDomainActive,
    filteredIssues,
  };
}

// ── Severity icon ──────────────────────────────────────────────────────────────

function SeverityIcon({
  severity,
}: {
  severity: "error" | "warning" | "info";
}) {
  if (severity === "error")
    return (
      <span className="vc-severity-icon vc-severity-error" title="Error">
        ⛔
      </span>
    );
  if (severity === "warning")
    return (
      <span className="vc-severity-icon vc-severity-warning" title="Warning">
        ⚠️
      </span>
    );
  return (
    <span className="vc-severity-icon vc-severity-info" title="Info">
      ℹ️
    </span>
  );
}

// ── Issue row ──────────────────────────────────────────────────────────────────

function IssueRow({
  issue,
  isSelected,
  onSelect,
  onNavigate,
}: {
  issue: ValidationIssue;
  isSelected: boolean;
  onSelect: (issue: ValidationIssue) => void;
  onNavigate?: (issue: ValidationIssue) => void;
}) {
  return (
    <li
      className={`vc-issue vc-issue-${issue.severity}${isSelected ? " vc-issue--selected" : ""}`}
      data-testid={`vc-issue-${issue.id}`}
      onClick={() => onSelect(issue)}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onSelect(issue);
        }
      }}
    >
      <SeverityIcon severity={issue.severity} />
      <span className={`vc-domain-badge vc-domain-${issue.domain}`}>
        {DOMAIN_LABELS[issue.domain]}
      </span>
      <span className="vc-issue-code">{issue.code}</span>
      <span className="vc-issue-message">{issue.message}</span>
      {issue.affected_entity_id && (
        <span className="vc-issue-ref" title="Affected entity">
          📍 {issue.affected_entity_id}
        </span>
      )}
      {issue.affected_asset_id && (
        <span className="vc-issue-ref" title="Affected asset">
          🗃️ {issue.affected_asset_id}
        </span>
      )}
      {issue.affected_scene_id && (
        <span className="vc-issue-ref" title="Affected scene">
          📄 {issue.affected_scene_id}
        </span>
      )}
    </li>
  );
}

// ── Left sidebar ────────────────────────────────────────────────────────────────

function Sidebar({
  grouped,
  filters,
  totalCount,
}: {
  grouped: GroupedIssues;
  filters: ReturnType<typeof useFilters>;
  totalCount: number;
}) {
  const domainCounts = DOMAIN_ORDER.map((d) => ({
    domain: d,
    label: DOMAIN_LABELS[d],
    count: filters.filteredIssues(grouped[d]).length,
    isActive: filters.isDomainActive(d),
  }));

  const activeErrorCount = DOMAIN_ORDER.reduce(
    (sum, d) => sum + grouped[d].filter((i) => i.severity === "error").length,
    0,
  );

  return (
    <aside className="vc-sidebar" data-testid="vc-sidebar" aria-label="Filters">
      <div className="vc-sidebar__section">
        <p className="vc-sidebar__section-label">Severity</p>
        {(["all", "error", "warning", "info"] as SeverityFilter[]).map((s) => (
          <button
            key={s}
            className={`vc-sidebar__filter-btn${filters.severity === s ? " vc-sidebar__filter-btn--active" : ""}`}
            onClick={() => filters.setSeverity(s)}
            data-testid={`vc-severity-filter-${s}`}
          >
            {s === "all" ? "All" : s.charAt(0).toUpperCase() + s.slice(1)}
            {s === "error" && activeErrorCount > 0 && (
              <span className="vc-sidebar__count vc-sidebar__count--error">
                {activeErrorCount}
              </span>
            )}
          </button>
        ))}
      </div>

      <div className="vc-sidebar__section">
        <p className="vc-sidebar__section-label">Domain</p>
        {domainCounts.map(({ domain, label, count, isActive }) => (
          <button
            key={domain}
            className={`vc-sidebar__filter-btn${!isActive ? " vc-sidebar__filter-btn--muted" : ""}`}
            onClick={() => filters.toggleDomain(domain)}
            data-testid={`vc-domain-filter-${domain}`}
            aria-pressed={isActive}
          >
            <span className={`vc-domain-dot vc-domain-dot--${domain}`} />
            {label}
            <span className="vc-sidebar__count">{count}</span>
          </button>
        ))}
      </div>

      <div className="vc-sidebar__footer">
        <span className="vc-sidebar__total">
          {totalCount} issue{totalCount !== 1 ? "s" : ""}
        </span>
      </div>
    </aside>
  );
}

// ── Center: issue list ─────────────────────────────────────────────────────────

function IssueList({
  grouped,
  filters,
  selectedIssue,
  onSelect,
}: {
  grouped: GroupedIssues;
  filters: ReturnType<typeof useFilters>;
  selectedIssue: ValidationIssue | null;
  onSelect: (issue: ValidationIssue) => void;
}) {
  const nonEmptyDomains = DOMAIN_ORDER.filter(
    (d) => filters.filteredIssues(grouped[d]).length > 0,
  );

  if (nonEmptyDomains.length === 0) {
    return (
      <div className="vc-list vc-list--empty" data-testid="vc-list-empty">
        <p>No issues match the current filters.</p>
      </div>
    );
  }

  return (
    <ul className="vc-list" data-testid="vc-list" role="list">
      {nonEmptyDomains.map((domain) => {
        const domainIssues = filters.filteredIssues(grouped[domain]);
        if (domainIssues.length === 0) return null;
        return (
          <li key={domain} className="vc-list__domain-group">
            <h3
              className="vc-list__domain-label"
              data-testid={`vc-domain-header-${domain}`}
            >
              <span className={`vc-domain-dot vc-domain-dot--${domain}`} />
              {DOMAIN_LABELS[domain]}
              <span className="vc-list__domain-count">
                {domainIssues.length}
              </span>
            </h3>
            <ul className="vc-list__issues">
              {domainIssues.map((issue) => (
                <IssueRow
                  key={issue.id}
                  issue={issue}
                  isSelected={selectedIssue?.id === issue.id}
                  onSelect={onSelect}
                />
              ))}
            </ul>
          </li>
        );
      })}
    </ul>
  );
}

// ── Right: issue detail ────────────────────────────────────────────────────────

function IssueDetail({
  issue,
  onNavigate,
  onClose,
}: {
  issue: ValidationIssue;
  onNavigate?: (issue: ValidationIssue) => void;
  onClose: () => void;
}) {
  const [copied, setCopied] = useState(false);
  // TASK-787 AC3: "go to source" exists only when a resource
  // actually resolves; otherwise the copiable diagnostic below is
  // the whole deliverable and nothing gets opened.
  const target = resolveValidationIssueTarget(issue);
  const canNavigate = !!onNavigate && target.kind !== "none";

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(
        formatValidationDiagnosticCopy(issue),
      );
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard unavailable (permissions/insecure context): the
      // diagnostic stays readable in the detail pane; never fake
      // a copy success.
      setCopied(false);
    }
  };

  return (
    <aside
      className="vc-detail"
      data-testid="vc-detail"
      aria-label="Issue detail"
    >
      <header className="vc-detail__header">
        <SeverityIcon severity={issue.severity} />
        <span className={`vc-domain-badge vc-domain-${issue.domain}`}>
          {DOMAIN_LABELS[issue.domain]}
        </span>
        <span className="vc-detail__code">{issue.code}</span>
        <button
          className="vc-detail__close"
          onClick={onClose}
          data-testid="vc-detail-close"
          title="Close detail"
          aria-label={`Close issue detail for ${issue.code}`}
        >
          ✕
        </button>
      </header>

      <p className="vc-detail__message">{issue.message}</p>

      <dl className="vc-detail__refs">
        {issue.affected_entity_id && (
          <>
            <dt>Entity</dt>
            <dd className="vc-detail__ref-value">{issue.affected_entity_id}</dd>
          </>
        )}
        {issue.affected_asset_id && (
          <>
            <dt>Asset</dt>
            <dd className="vc-detail__ref-value">{issue.affected_asset_id}</dd>
          </>
        )}
        {issue.affected_scene_id && (
          <>
            <dt>Scene</dt>
            <dd className="vc-detail__ref-value">{issue.affected_scene_id}</dd>
          </>
        )}
        {issue.affected_component_type_id && (
          <>
            <dt>Component</dt>
            <dd className="vc-detail__ref-value">
              {issue.affected_component_type_id}
            </dd>
          </>
        )}
        {issue.affected_field_path && (
          <>
            <dt>Field</dt>
            <dd className="vc-detail__ref-value">
              {issue.affected_field_path}
            </dd>
          </>
        )}
        {issue.resource_ref && (
          <>
            <dt>Resource</dt>
            <dd
              className="vc-detail__ref-value"
              data-testid="vc-detail-resource"
            >
              {issue.resource_ref}
            </dd>
          </>
        )}
        {issue.holder_ref && (
          <>
            <dt>Holder</dt>
            <dd className="vc-detail__ref-value">{issue.holder_ref}</dd>
          </>
        )}
        {issue.revision && (
          <>
            <dt>Revision</dt>
            <dd
              className="vc-detail__ref-value"
              data-testid="vc-detail-revision"
            >
              {issue.revision}
            </dd>
          </>
        )}
        {issue.cause && (
          <>
            <dt>Cause</dt>
            <dd className="vc-detail__ref-value" data-testid="vc-detail-cause">
              {issue.cause}
            </dd>
          </>
        )}
      </dl>

      <div className="vc-detail__actions">
        {canNavigate && (
          <button
            className="vc-btn vc-btn--primary"
            onClick={() => {
              // TASK-787 AC1: silently remember this diagnostic as
              // the pending focus — after opening its resource and
              // coming back (panel closed/reopened), the same
              // issue is selected again instead of the first error.
              // Silent (no focus event): the mounted center would
              // consume an event-path request immediately.
              rememberValidationFocus(issue);
              // Notify the already-mounted Inspector so it can focus the
              // affected field in place (TASK-31 AC3). Dispatched before
              // onNavigate selects the entity; the Inspector keeps the
              // pending target until the field row exists.
              const detail: ValidationNavigateDetail = {
                entityId: issue.affected_entity_id,
                typeId: issue.affected_component_type_id,
                fieldPath: issue.affected_field_path,
                assetId: issue.affected_asset_id,
                sceneId: issue.affected_scene_id,
                resourceRef: issue.resource_ref,
                holderRef: issue.holder_ref,
              };
              window.dispatchEvent(
                new CustomEvent(VALIDATION_NAVIGATE_EVENT, { detail }),
              );
              onNavigate?.(issue);
            }}
            data-testid="vc-detail-navigate"
          >
            Go to source
          </button>
        )}
        <button
          className="vc-btn"
          onClick={() => void handleCopy()}
          data-testid="vc-detail-copy"
        >
          {copied ? "Copied" : "Copy diagnostic"}
        </button>
      </div>
    </aside>
  );
}

// ── Main component ─────────────────────────────────────────────────────────────

export default function ValidationCenter({ onClose, onNavigate }: Props) {
  const [issues, setIssues] = useState<ValidationIssue[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selectedIssue, setSelectedIssue] = useState<ValidationIssue | null>(
    null,
  );
  const filters = useFilters();

  // TASK-343: focus requested by another surface (ProblemsTab link, or
  // the `__navigateToValidationIssue` bridge global set before opening).
  // The event-path request lives in the service module
  // (`peekValidationFocus`) so it survives this panel being closed;
  // `consumedGlobalFocusRef` stops the bridge global from re-selecting
  // the same issue on every refresh after it was already applied.
  const consumedGlobalFocusRef = useRef<string | null>(null);
  const issuesRef = useRef<ValidationIssue[]>([]);
  issuesRef.current = issues;

  const selectIssue = (issue: ValidationIssue) => {
    setSelectedIssue(issue);
    // Make the focused row visible under the current filters, not only
    // the detail pane.
    filters.setSeverity("all");
    if (!filters.isDomainActive(issue.domain)) {
      filters.toggleDomain(issue.domain);
    }
  };

  const focusIssueById = (
    issueId: string,
    list: ValidationIssue[],
  ): boolean => {
    const match = list.find((i) => i.id === issueId);
    if (!match) return false;
    selectIssue(match);
    return true;
  };

  // TASK-787 AC3: per-fetch sequence. A fetch that finishes after
  // a newer one started is dropped wholesale — its (older) issue
  // list must never overwrite the newer one and resurrect an
  // alert the newer pass already retired.
  const fetchSeqRef = useRef(0);

  const fetchIssues = async () => {
    const mySeq = ++fetchSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const result = await getAllValidationIssues();
      if (mySeq !== fetchSeqRef.current) return;
      setIssues(result);
      issuesRef.current = result;
      // TASK-787 AC2/AC3: reconcile the selection with this pass —
      // refresh the selected issue object when it survives (same
      // id, fresh revision/cause), retire the detail when the
      // corrected alert is gone instead of resurrecting it from
      // the stale snapshot.
      if (selectedIssue) {
        const fresh = result.find((i) => i.id === selectedIssue.id);
        setSelectedIssue(fresh ?? null);
      }
      const globalFocus = (window as unknown as Record<string, unknown>)
        .__focusedValidationIssueId;
      const pendingFocus = peekValidationFocus();
      const wantedFocusId =
        pendingFocus?.issueId ??
        (typeof globalFocus === "string" &&
        globalFocus !== consumedGlobalFocusRef.current
          ? globalFocus
          : null);
      let focused = false;
      if (wantedFocusId) {
        focused = focusIssueById(wantedFocusId, result);
        if (
          !focused &&
          pendingFocus?.issue &&
          pendingFocus.issue.id === wantedFocusId &&
          // TASK-787 AC3: the snapshot fallback exists for one-shot
          // local-registry issues (schema/AI) that a fetch can never
          // re-read. A re-fetchable issue absent from this fresh
          // pass was retired (e.g. corrected while away) — an older
          // snapshot must not resurrect it.
          (pendingFocus.issue.category === "schema" ||
            pendingFocus.issue.category === "ai")
        ) {
          // One-shot registry issue already drained by the requesting
          // surface: open its detail from the event snapshot (the row
          // is absent from this fetch's list by construction).
          selectIssue(pendingFocus.issue);
          focused = true;
        }
        if (focused) {
          consumeValidationFocus(wantedFocusId);
          if (typeof globalFocus === "string") {
            consumedGlobalFocusRef.current = globalFocus;
          }
        }
      }
      // Auto-select first error if nothing selected.
      if (!focused && !selectedIssue && result.length > 0) {
        const firstError =
          result.find((i) => i.severity === "error") ?? result[0];
        setSelectedIssue(firstError);
      }
    } catch (e) {
      if (mySeq !== fetchSeqRef.current) return;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (mySeq === fetchSeqRef.current) {
        setLoading(false);
      }
    }
  };

  useEffect(() => {
    void fetchIssues();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Already-mounted case: a surface asks for an issue while the center
  // is open (ProblemsTab stays clickable behind the fixed panel).
  useEffect(() => {
    const onFocus = (event: Event) => {
      const detail = (event as CustomEvent<ValidationFocusDetail>).detail;
      if (!detail?.issueId) return;
      if (focusIssueById(detail.issueId, issuesRef.current)) {
        consumeValidationFocus(detail.issueId);
        consumedGlobalFocusRef.current = detail.issueId;
      } else if (
        detail.issue &&
        (detail.issue.category === "schema" || detail.issue.category === "ai")
      ) {
        // TASK-787 AC3: same anti-resurrection rule as the mount
        // fetch — snapshots only for one-shot local issues.
        selectIssue(detail.issue);
        consumeValidationFocus(detail.issueId);
        consumedGlobalFocusRef.current = detail.issueId;
      }
      // Otherwise the request stays pending in the service module and
      // the next fetch applies it (opened-while-loading case).
    };
    window.addEventListener(VALIDATION_FOCUS_EVENT, onFocus);
    return () => window.removeEventListener(VALIDATION_FOCUS_EVENT, onFocus);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filters]);

  const grouped = groupByDomain(issues);
  const totalCount = issues.length;
  const errorCount = issues.filter((i) => i.severity === "error").length;
  const warningCount = issues.filter((i) => i.severity === "warning").length;

  const handleSelect = (issue: ValidationIssue) => setSelectedIssue(issue);
  const handleDetailClose = () => setSelectedIssue(null);

  return (
    <aside
      className="validation-center validation-center--inbox"
      data-testid="validation-center"
    >
      {/* Header */}
      <header className="vc-header">
        <h2 className="vc-title">
          Validation Center
          {totalCount > 0 && (
            <span className="vc-total-badge" data-testid="vc-total-badge">
              {totalCount}
            </span>
          )}
        </h2>
        <div className="vc-header-actions">
          {(errorCount > 0 || warningCount > 0) && (
            <span className="vc-header-summary" data-testid="vc-header-summary">
              {errorCount > 0 && (
                <span className="vc-header-summary__errors">
                  {errorCount} error{errorCount !== 1 ? "s" : ""}
                </span>
              )}
              {errorCount > 0 && warningCount > 0 && ", "}
              {warningCount > 0 && (
                <span className="vc-header-summary__warnings">
                  {warningCount} warning{warningCount !== 1 ? "s" : ""}
                </span>
              )}
            </span>
          )}
          <button
            className="vc-refresh-btn"
            onClick={() => void fetchIssues()}
            disabled={loading}
            title="Refresh"
            aria-label="Refresh validation issues"
            data-testid="vc-refresh-btn"
          >
            ↻
          </button>
          <button
            className="vc-close-btn"
            onClick={onClose}
            title="Close"
            aria-label="Close validation center"
            data-testid="vc-close-btn"
          >
            ✕
          </button>
        </div>
      </header>

      {/* 3-column inbox body */}
      <div className="vc-body vc-body--inbox">
        {/* Left: filters */}
        <Sidebar grouped={grouped} filters={filters} totalCount={totalCount} />

        {/* Center: grouped issue list */}
        <section className="vc-center" aria-label="Issue list">
          {loading && (
            <p className="vc-loading" data-testid="vc-loading">
              Loading...
            </p>
          )}
          {error && (
            <p className="vc-error" data-testid="vc-error">
              {error}
            </p>
          )}
          {!loading && !error && totalCount === 0 && (
            <div className="vc-empty" data-testid="vc-empty">
              <p>✅ No issues found — project is healthy</p>
            </div>
          )}
          {!loading && !error && totalCount > 0 && (
            <IssueList
              grouped={grouped}
              filters={filters}
              selectedIssue={selectedIssue}
              onSelect={handleSelect}
            />
          )}
        </section>

        {/* Right: issue detail — only shown when an issue is selected */}
        {selectedIssue && (
          <IssueDetail
            issue={selectedIssue}
            onNavigate={onNavigate}
            onClose={handleDetailClose}
          />
        )}
      </div>
    </aside>
  );
}
