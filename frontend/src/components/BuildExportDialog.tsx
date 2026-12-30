/**
 * BuildExportDialog — create, run and share the chosen version
 * from Build Game / Export Game (TASK-586, PG-09 R16).
 *
 * This page cannot run the native builders, open a host folder,
 * or stat the host disk — and the dialog never pretends
 * otherwise (TASK-581 honesty inherited). The primary action
 * (TASK-603: labelled as a download, never as building or
 * launching here) prepares ONE precise revision of this origin's
 * project as a downloadable package (destination + profile/
 * target + chosen start scene from the ordered scene list) and
 * shows the exact native commands: build, build with `--run`
 * (TASK-580), open-folder, and export of the identified build
 * by its immutable id (TASK-582). Nothing is launched,
 * connected or executed from here; if the project changed
 * while the package was prepared, the done screen says so and
 * offers a rebuild instead of hiding the drift.
 *
 * TASK-791: the dialog tracks ONE build by its operation ID
 * from opening (start scene or campaign entry, dependency
 * diagnostics, Linux target) through preparation phases,
 * cancellation, the verification re-check and the done/error
 * screens. Without a linked host the native assembly stays a
 * visible PENDING request (operation id + packed revision +
 * exact commands pinned with `--expected-revision`); nothing
 * claims a native build ran. A failed flight keeps the
 * previous package's identity on screen.
 *
 * Keyboard contract (AC3): Escape closes (during preparation it
 * cancels the preparation and returns to the choice screen),
 * Tab cycles inside the modal, focus returns to the opener on
 * close, and every control carries a stable data-testid plus
 * accessible text. Ctrl+E remains Export Rust — Build/Export
 * Game take no shortcut.
 *
 * Text is in English, matching the rest of the visible UI.
 */

import { useEffect, useRef, useState } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import {
  buildExportCommand,
  buildExportPendingHostRequest,
  BUILD_EXPORT_PHASES,
  BUILD_EXPORT_PHASE_LABELS,
  BUILD_EXPORT_PROFILES,
  BUILD_EXPORT_TARGETS,
  defaultBuildDestination,
  formatBytes,
  validateBuildDestination,
  validateBuildId,
  validateStorageSpace,
  type BuildExportConfirmArgs,
  type BuildExportDialogState,
} from "../services/build-export-handoff";

export interface BuildExportDialogProps {
  /** Dialog state machine (never `closed` while mounted). */
  state: Exclude<BuildExportDialogState, { kind: "closed" }>;
  /** `window.location.origin` — the storage this package came from. */
  origin: string;
  /** Persistent File-menu trigger; focus returns here on close (TASK-72). */
  openerRef?: React.RefObject<HTMLElement | null>;
  onConfirm: (args: BuildExportConfirmArgs) => void;
  /** Close with zero effects (selection screen / done / error). */
  onCancel: () => void;
  /** Abort a running preparation and return to the choice screen. */
  onCancelPhase: () => void;
  /** Error → back to the choice screen (plan preserved). */
  onBack: () => void;
  /** Error → re-run the failed preparation with the same choices. */
  onRetry: () => void;
  /** Diagnostic → jump to its scene/resource (closes the dialog). */
  onLocate: (originPath: string) => void;
}

type CopyKey = "build" | "buildRun" | "openFolder" | "export";

function locateTestId(originPath: string): string {
  const slug = originPath
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `build-export-locate-${slug || "root"}`;
}

export default function BuildExportDialog({
  state,
  origin,
  openerRef,
  onConfirm,
  onCancel,
  onCancelPhase,
  onBack,
  onRetry,
  onLocate,
}: BuildExportDialogProps) {
  const working = state.kind === "working";
  const { ref: overlayRef, onKeyDown: handleKeyDown } = useDialogKeyboard(
    working ? onCancelPhase : onCancel,
    { openerRef },
  );

  const plan = state.kind === "choose" ? state.plan : null;
  const [destination, setDestination] = useState(() =>
    plan ? defaultBuildDestination(plan.projectName) : "dist/games/game",
  );
  const [profile, setProfile] = useState<string>(BUILD_EXPORT_PROFILES[0]);
  const [target, setTarget] = useState<string>(BUILD_EXPORT_TARGETS[0]);
  const [startScenePath, setStartScenePath] = useState<string | null>(
    plan?.startScenePath ?? null,
  );
  const [storage, setStorage] = useState<{
    quota: number | null;
    usage: number | null;
  }>({ quota: null, usage: null });
  const [copyState, setCopyState] = useState<
    Partial<Record<CopyKey, "copied" | "failed">>
  >({});
  const destinationRef = useRef<HTMLInputElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  // Browser storage headroom for the space guard (AC3): the page
  // cannot stat the host disk, but the origin quota decides
  // whether the package download itself fits here.
  useEffect(() => {
    let live = true;
    const estimate = navigator.storage?.estimate?.bind(navigator.storage);
    if (!estimate) return;
    estimate()
      .then((info) => {
        if (live) {
          setStorage({
            quota: info.quota ?? null,
            usage: info.usage ?? null,
          });
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  const isDone = state.kind === "done";
  useEffect(() => {
    if (isDone) {
      closeRef.current?.focus();
    } else if (state.kind === "choose") {
      destinationRef.current?.focus();
    }
  }, [isDone, state.kind]);

  const handleCopy = async (key: CopyKey, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopyState((prev) => ({ ...prev, [key]: "copied" }));
    } catch {
      setCopyState((prev) => ({ ...prev, [key]: "failed" }));
    }
  };

  const copyFeedback = (key: CopyKey) => {
    if (copyState[key] === "copied") {
      return (
        <span role="status" style={{ fontSize: 13 }}>
          Copied.
        </span>
      );
    }
    if (copyState[key] === "failed") {
      return (
        <span role="status" style={{ fontSize: 13 }}>
          Copy failed — select the command text and copy it manually.
        </span>
      );
    }
    return null;
  };

  const destinationProblem =
    plan !== null
      ? validateBuildDestination(destination, plan.topLevelEntries)
      : null;
  const spaceProblem =
    plan !== null
      ? validateStorageSpace(plan.estimateBytes, storage.quota, storage.usage)
      : null;
  const planBlocking = plan?.diagnostics.filter((d) => d.blocking) ?? [];
  const confirmDisabled =
    working ||
    planBlocking.length > 0 ||
    destinationProblem !== null ||
    spaceProblem !== null ||
    (plan !== null && plan.startScenePath === null);

  const mode = state.kind === "done" ? state.result.mode : state.mode;
  const title = mode === "export" ? "Export Game" : "Build Game";

  // TASK-791 AC3: the still-pending native assembly, named by
  // the operation id that produced the package. Rendered (not
  // executed) whenever a done result carries an operation id.
  const pendingRequest =
    state.kind === "done" && state.result.operationId !== null
      ? buildExportPendingHostRequest({
          operationId: state.result.operationId,
          revision: state.result.fingerprintBefore,
          destination: state.result.destination,
          profile: state.result.profile,
          target: state.result.target,
          startScenePath: state.result.startScenePath,
          packageSha256: state.result.packageSha256,
        })
      : null;

  const confirmArgs = (): BuildExportConfirmArgs => ({
    profile,
    target,
    destination: destination.trim(),
    startScenePath,
  });

  // Export-by-id form (TASK-582): the build folder and its
  // immutable id come from the native build's BUILD-INFO.json;
  // the dialog only assembles the exact command, never packs.
  const [exportBuildDir, setExportBuildDir] = useState(destination);
  const [exportBuildId, setExportBuildId] = useState("");
  const [exportOutTar, setExportOutTar] = useState(`${destination}.tar.gz`);
  useEffect(() => {
    if (state.kind === "done") {
      setExportBuildDir(state.result.destination);
      setExportOutTar(`${state.result.destination}.tar.gz`);
    }
    // Only the transition INTO done re-seeds the export form.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isDone]);
  const exportIdProblem = validateBuildId(exportBuildId);
  const exportCommand =
    exportIdProblem === null
      ? buildExportCommand({
          buildDir: exportBuildDir.trim(),
          outTar: exportOutTar.trim(),
          buildId: exportBuildId,
        })
      : null;

  const renderExportSection = (testIdPrefix: string) => (
    <section
      aria-labelledby={`${testIdPrefix}-export-title`}
      style={{ marginTop: 12 }}
    >
      <h4 id={`${testIdPrefix}-export-title`} style={{ margin: "8px 0 4px" }}>
        Export an identified build
      </h4>
      <p
        data-testid="build-export-export-help"
        style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}
      >
        Export packs an existing native build folder by its immutable id — it
        never rebuilds the project. The id is not a property inside{" "}
        <code>BUILD-INFO.json</code> (that file has no <code>build_id</code>{" "}
        property): it is the SHA-256 of the <code>BUILD-INFO.json</code> file
        bytes, or the <code>build_id</code> printed in the native build receipt.
        The <code>plan_fingerprint</code> property inside{" "}
        <code>BUILD-INFO.json</code> is also accepted as the id. Get the SHA-256
        in a terminal with{" "}
        <code data-testid="build-export-export-sha-hint">
          sha256sum &apos;
          {`${exportBuildDir.trim().replace(/\/+$/, "")}/BUILD-INFO.json`}
          &apos;
        </code>{" "}
        — the printed hex digest is the id. A wrong id refuses to export
        (build_id_mismatch), packs nothing, and — this command passes no{" "}
        <code>--force</code> — leaves any previous export file untouched. This
        page packs nothing itself; run the command below in a terminal.
      </p>
      <label style={{ display: "block", fontSize: 13, padding: "3px 0" }}>
        Build folder{" "}
        <input
          type="text"
          value={exportBuildDir}
          aria-label="Build folder to export"
          data-testid="build-export-export-build-dir"
          style={{ width: "70%" }}
          onChange={(e) => setExportBuildDir(e.target.value)}
        />
      </label>
      <label style={{ display: "block", fontSize: 13, padding: "3px 0" }}>
        Build id (SHA-256 of BUILD-INFO.json bytes){" "}
        <input
          type="text"
          value={exportBuildId}
          aria-label="Immutable build id: SHA-256 of the BUILD-INFO.json bytes, or build_id from the native build receipt"
          data-testid="build-export-export-build-id"
          style={{ width: "70%" }}
          onChange={(e) => setExportBuildId(e.target.value)}
        />
      </label>
      <label style={{ display: "block", fontSize: 13, padding: "3px 0" }}>
        Export file (.tar.gz){" "}
        <input
          type="text"
          value={exportOutTar}
          aria-label="Export tarball path"
          data-testid="build-export-export-out"
          style={{ width: "70%" }}
          onChange={(e) => setExportOutTar(e.target.value)}
        />
      </label>
      {exportBuildId.trim() && exportIdProblem !== null && (
        <p role="alert" style={{ color: "#fbd38d", fontSize: 13 }}>
          {exportIdProblem.message}
        </p>
      )}
      {exportCommand !== null && (
        <>
          <pre
            data-testid="build-export-export-command"
            style={{
              fontSize: 12,
              lineHeight: 1.5,
              background: "var(--color-bg-inset, #1a202c)",
              padding: 10,
              borderRadius: 6,
              overflowX: "auto",
              whiteSpace: "pre",
            }}
          >
            {exportCommand}
          </pre>
          <button
            type="button"
            aria-label="Copy export command"
            data-testid="build-export-export-copy-btn"
            onClick={() => void handleCopy("export", exportCommand)}
          >
            Copy export command
          </button>{" "}
          {copyFeedback("export")}
        </>
      )}
    </section>
  );

  const renderDiagnostics = (
    items: readonly {
      code: string;
      message: string;
      originPath: string | null;
    }[],
  ) =>
    items.length > 0 ? (
      <ul
        data-testid="build-export-diagnostics"
        style={{ margin: "8px 0", paddingLeft: 18, fontSize: 13 }}
      >
        {items.map((d, i) => (
          <li
            key={`${d.code}-${i}`}
            data-testid={`build-export-diagnostic-${d.code}`}
            style={{ color: "#fbd38d", lineHeight: 1.5, padding: "2px 0" }}
          >
            {d.message}{" "}
            {d.originPath && (
              <button
                type="button"
                aria-label={`Locate ${d.originPath}: ${d.message}`}
                data-testid={locateTestId(d.originPath)}
                onClick={() => onLocate(d.originPath!)}
              >
                Locate {d.originPath}
              </button>
            )}
          </li>
        ))}
      </ul>
    ) : null;

  const commandPreStyle = {
    fontSize: 12,
    lineHeight: 1.5,
    background: "var(--color-bg-inset, #1a202c)",
    padding: 10,
    borderRadius: 6,
    overflowX: "auto" as const,
    whiteSpace: "pre" as const,
  };

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay"
      data-testid="build-export-dialog"
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          if (working) onCancelPhase();
          else onCancel();
        }
      }}
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="build-export-dialog-title"
        style={{ maxWidth: 680, maxHeight: "92vh", overflowY: "auto" }}
      >
        <h3 id="build-export-dialog-title" style={{ marginBottom: 8 }}>
          {title}
        </h3>

        {state.kind === "done" ? (
          <>
            <p style={{ color: "#cbd5e0", fontSize: 14, lineHeight: 1.5 }}>
              <strong>
                Build package downloaded — nothing was built or launched.
              </strong>{" "}
              {state.result.downloadName} holds {state.result.fileCount} file(s)
              (~{formatBytes(state.result.estimateBytes)}) of{" "}
              {state.result.projectName} v{state.result.projectVersion}. Verify
              its SHA-256, extract it, and run the build command below in a
              terminal yourself.
            </p>
            {(state.result.changedDuringBuild ||
              state.result.changedSinceOpened) && (
              <p
                role="alert"
                data-testid="build-export-changed-warning"
                style={{ color: "#fbd38d", fontSize: 14, lineHeight: 1.5 }}
              >
                The project changed{" "}
                {state.result.changedDuringBuild
                  ? "while this package was being prepared"
                  : "since you opened this dialog"}
                . The package holds the revision at preparation start
                (fingerprint {state.result.fingerprintBefore.slice(0, 12)}…);
                the current project is{" "}
                {state.result.fingerprintAfter.slice(0, 12)}…. Rebuild to
                package the current version.
              </p>
            )}
            {pendingRequest !== null && (
              <p
                data-testid="build-export-pending-host-request"
                role="status"
                style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}
              >
                Pending host build request{" "}
                <code data-testid="build-export-pending-operation-id">
                  {pendingRequest.operationId}
                </code>{" "}
                — no host is linked to this page, so the native build
                has NOT run here (status: {pendingRequest.status},
                executed: false). The commands below are that exact
                request, pinned to revision{" "}
                <code>{pendingRequest.revision}</code>; run them on a
                host to assemble the game.
              </p>
            )}
            <dl
              data-testid="build-export-result"
              style={{ fontSize: 13, lineHeight: 1.6, color: "#cbd5e0" }}
            >
              {state.result.operationId !== null && (
                <div>
                  <dt style={{ display: "inline", fontWeight: 600 }}>
                    Operation ID:{" "}
                  </dt>
                  <dd
                    style={{ display: "inline", wordBreak: "break-all" }}
                    data-testid="build-export-result-operation-id"
                  >
                    {state.result.operationId}
                  </dd>
                </div>
              )}
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Revision (plan fingerprint):{" "}
                </dt>
                <dd
                  style={{ display: "inline", wordBreak: "break-all" }}
                  data-testid="build-export-result-revision"
                >
                  {state.result.fingerprintBefore}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Destination:{" "}
                </dt>
                <dd style={{ display: "inline" }}>
                  {state.result.destination}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Profile / target:{" "}
                </dt>
                <dd style={{ display: "inline" }}>
                  {state.result.profile} / {state.result.target}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Start scene:{" "}
                </dt>
                <dd style={{ display: "inline" }}>
                  {state.result.startScenePath ?? "—"}
                  {state.result.startResolution
                    ? ` (${state.result.startResolution})`
                    : ""}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>Icon: </dt>
                <dd style={{ display: "inline" }}>
                  {state.result.iconPath ?? "none in project"}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Package SHA-256:{" "}
                </dt>
                <dd
                  style={{ display: "inline", wordBreak: "break-all" }}
                  data-testid="build-export-result-sha"
                >
                  {state.result.packageSha256}
                </dd>
              </div>
            </dl>
            <p style={{ fontSize: 13, fontWeight: 600 }}>Build (terminal):</p>
            <pre
              data-testid="build-export-result-command"
              style={commandPreStyle}
            >
              {state.result.commands.build}
            </pre>
            <button
              type="button"
              aria-label="Copy build command"
              data-testid="build-export-copy-build-btn"
              onClick={() =>
                void handleCopy("build", state.result.commands.build)
              }
            >
              Copy build command
            </button>{" "}
            {copyFeedback("build")}
            <p style={{ fontSize: 13, fontWeight: 600, marginTop: 10 }}>
              Build &amp; Run (builds, then launches the game window):
            </p>
            <pre
              data-testid="build-export-result-command-run"
              style={commandPreStyle}
            >
              {state.result.commands.buildRun}
            </pre>
            <button
              type="button"
              aria-label="Copy Build and Run command"
              data-testid="build-export-copy-run-btn"
              onClick={() =>
                void handleCopy("buildRun", state.result.commands.buildRun)
              }
            >
              Copy Build &amp; Run command
            </button>{" "}
            {copyFeedback("buildRun")}
            <p style={{ fontSize: 13, fontWeight: 600, marginTop: 10 }}>
              Open the built folder (run on the host; this page cannot open host
              folders):
            </p>
            <pre
              data-testid="build-export-result-open-command"
              style={commandPreStyle}
            >
              {state.result.commands.openFolder}
            </pre>
            <button
              type="button"
              aria-label="Copy open-folder command"
              data-testid="build-export-copy-open-btn"
              onClick={() =>
                void handleCopy("openFolder", state.result.commands.openFolder)
              }
            >
              Copy open-folder command
            </button>{" "}
            {copyFeedback("openFolder")}
            {renderExportSection("build-export")}
            <div className="dialog-actions">
              {(state.result.changedDuringBuild ||
                state.result.changedSinceOpened) && (
                <button
                  type="button"
                  aria-label="Rebuild the package from the current project"
                  data-testid="build-export-rebuild-btn"
                  onClick={() =>
                    onConfirm({
                      profile: state.result.profile,
                      target: state.result.target,
                      destination: state.result.destination,
                      startScenePath: state.result.startScenePath,
                    })
                  }
                >
                  Rebuild with current project
                </button>
              )}
              <button
                ref={closeRef}
                type="button"
                className="primary"
                onClick={onCancel}
                data-testid="build-export-close-btn"
              >
                Close
              </button>
            </div>
          </>
        ) : state.kind === "working" ? (
          <>
            <p style={{ color: "#cbd5e0", fontSize: 14, lineHeight: 1.5 }}>
              Preparing the build package from this origin&apos;s storage —
              nothing is built or launched from this page.
            </p>
            <ol
              aria-label="Build preparation phases"
              style={{ fontSize: 13, lineHeight: 1.7, paddingLeft: 22 }}
            >
              {BUILD_EXPORT_PHASES.map((phase, index) => {
                const done = index < state.phaseIndex;
                const current = index === state.phaseIndex;
                return (
                  <li
                    key={phase}
                    data-testid={`build-export-phase-${phase}`}
                    aria-current={current ? "step" : undefined}
                    style={{
                      color: done || current ? "#e2e8f0" : "#718096",
                      fontWeight: current ? 700 : 400,
                    }}
                  >
                    {BUILD_EXPORT_PHASE_LABELS[phase]}
                    {done ? " — done" : current ? " …" : ""}
                  </li>
                );
              })}
            </ol>
            <p
              role="status"
              data-testid="build-export-working-status"
              style={{ fontSize: 13 }}
            >
              Phase {state.phaseIndex + 1} of {BUILD_EXPORT_PHASES.length}:{" "}
              {BUILD_EXPORT_PHASE_LABELS[state.phase]}
            </p>
            <p
              data-testid="build-export-operation-id"
              style={{ fontSize: 13, color: "#cbd5e0" }}
            >
              Operation ID:{" "}
              <code style={{ wordBreak: "break-all" }}>
                {state.operationId}
              </code>{" "}
              — this preparation is tracked by this ID until it is
              verified, cancelled or fails. Cancelling downloads
              nothing.
            </p>
            <div className="dialog-actions">
              <button
                type="button"
                aria-label="Cancel build preparation"
                data-testid="build-export-cancel-phase-btn"
                onClick={onCancelPhase}
              >
                Cancel preparation
              </button>
            </div>
          </>
        ) : (
          <>
            <p
              id="build-export-no-host-hint"
              data-testid="build-export-no-host-hint"
              style={{ color: "#cbd5e0", fontSize: 14, lineHeight: 1.5 }}
            >
              This page cannot build or launch a game on your machine.
              Confirming only prepares a download: a package of one precise
              revision plus the exact native commands (build / Build &amp; Run /
              export) to run in a terminal — nothing is built, launched or
              executed from here.
            </p>
            <p
              data-testid="build-export-origin"
              style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}
            >
              This project lives in this origin&apos;s browser storage (
              <code>{origin}</code>). Opening the editor on another port or
              origin shows a different, empty project.
            </p>

            {state.kind === "error" && (
              <>
                <p
                  role="alert"
                  data-testid="build-export-error"
                  style={{ color: "#fbd38d", fontSize: 14, lineHeight: 1.5 }}
                >
                  {state.message}
                </p>
                {state.operationId !== null && (
                  <p
                    data-testid="build-export-error-operation-id"
                    style={{ color: "#cbd5e0", fontSize: 13 }}
                  >
                    Failed operation ID:{" "}
                    <code style={{ wordBreak: "break-all" }}>
                      {state.operationId}
                    </code>
                  </p>
                )}
                {state.previousResult !== null && (
                  <p
                    role="status"
                    data-testid="build-export-previous-package"
                    style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}
                  >
                    Previous package preserved — the failed attempt
                    downloaded nothing new. Its SHA-256 is{" "}
                    <code
                      data-testid="build-export-previous-package-sha"
                      style={{ wordBreak: "break-all" }}
                    >
                      {state.previousResult.packageSha256}
                    </code>
                    {state.previousResult.operationId !== null &&
                      ` (operation ${state.previousResult.operationId}, revision ${state.previousResult.fingerprintBefore.slice(0, 12)}…)`}
                    . It stays valid for the host build command from
                    its own done screen.
                  </p>
                )}
              </>
            )}

            {plan !== null && (
              <>
                <dl
                  data-testid="build-export-plan-summary"
                  style={{ fontSize: 13, lineHeight: 1.6, color: "#cbd5e0" }}
                >
                  <div>
                    <dt style={{ display: "inline", fontWeight: 600 }}>
                      Project:{" "}
                    </dt>
                    <dd style={{ display: "inline" }}>
                      {plan.projectName} v{plan.projectVersion}
                    </dd>
                  </div>
                  <div>
                    <dt style={{ display: "inline", fontWeight: 600 }}>
                      Icon:{" "}
                    </dt>
                    <dd style={{ display: "inline" }}>
                      {plan.iconPath ?? "none in project"}
                    </dd>
                  </div>
                  {plan.campaign !== null && (
                    <div>
                      <dt style={{ display: "inline", fontWeight: 600 }}>
                        Campaign:{" "}
                      </dt>
                      <dd
                        style={{ display: "inline" }}
                        data-testid="build-export-campaign"
                      >
                        {plan.campaign.path} — entry level{" "}
                        {plan.campaign.entryLevelId} (
                        {plan.campaign.levelIds.length} level
                        {plan.campaign.levelIds.length === 1 ? "" : "s"}:{" "}
                        {plan.campaign.levelIds.join(", ")})
                      </dd>
                    </div>
                  )}
                  <div>
                    <dt style={{ display: "inline", fontWeight: 600 }}>
                      Estimated size:{" "}
                    </dt>
                    <dd
                      style={{ display: "inline" }}
                      data-testid="build-export-estimate"
                    >
                      ~{formatBytes(plan.estimateBytes)} ({plan.fileCount} file
                      {plan.fileCount === 1 ? "" : "s"})
                    </dd>
                  </div>
                </dl>

                {renderDiagnostics(plan.diagnostics)}
                {destinationProblem !== null &&
                  renderDiagnostics([destinationProblem])}
                {spaceProblem !== null && renderDiagnostics([spaceProblem])}

                <label
                  style={{ display: "block", fontSize: 13, padding: "3px 0" }}
                >
                  Destination folder{" "}
                  <input
                    ref={destinationRef}
                    type="text"
                    value={destination}
                    aria-label="Build destination folder"
                    data-testid="build-export-destination"
                    style={{ width: "62%" }}
                    onChange={(e) => setDestination(e.target.value)}
                  />
                </label>
                <label
                  style={{ display: "block", fontSize: 13, padding: "3px 0" }}
                >
                  Distribution profile{" "}
                  <select
                    value={profile}
                    aria-label="Distribution profile"
                    data-testid="build-export-profile"
                    onChange={(e) => setProfile(e.target.value)}
                  >
                    {BUILD_EXPORT_PROFILES.map((p) => (
                      <option key={p} value={p}>
                        {p}
                      </option>
                    ))}
                  </select>
                </label>
                <label
                  style={{ display: "block", fontSize: 13, padding: "3px 0" }}
                >
                  Target{" "}
                  <select
                    value={target}
                    aria-label="Build target"
                    data-testid="build-export-target"
                    onChange={(e) => setTarget(e.target.value)}
                  >
                    {BUILD_EXPORT_TARGETS.map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                </label>

                <fieldset
                  style={{
                    margin: "10px 0",
                    maxHeight: 210,
                    overflowY: "auto",
                  }}
                >
                  <legend style={{ fontWeight: 600, fontSize: 14 }}>
                    Start scene (distribution order)
                  </legend>
                  {plan.scenes.length === 0 ? (
                    <p role="alert" style={{ fontSize: 13 }}>
                      No scenes in this project yet — save a scene first.
                    </p>
                  ) : (
                    plan.scenes.map((scene, index) => (
                      <label
                        key={scene.path}
                        style={{
                          display: "block",
                          fontSize: 13,
                          padding: "4px 0",
                        }}
                      >
                        <input
                          type="radio"
                          name="build-export-start-scene"
                          aria-label={`Start scene ${index + 1}: ${scene.name}`}
                          data-testid={`build-export-scene-${scene.path
                            .split("/")
                            .pop()!
                            .replace(/\.scene\.json$/, "")}`}
                          checked={startScenePath === scene.path}
                          onChange={() => setStartScenePath(scene.path)}
                        />{" "}
                        <span aria-hidden="true">▣</span> {index + 1}.{" "}
                        {scene.name} ({scene.path}) · v{scene.shortVersion} ·{" "}
                        {formatBytes(scene.bytes)}
                        {scene.isStart ? " · start scene" : ""}
                      </label>
                    ))
                  )}
                  {plan.startResolution && (
                    <p
                      data-testid="build-export-start-resolution"
                      style={{
                        color: "#cbd5e0",
                        fontSize: 12,
                        lineHeight: 1.5,
                      }}
                    >
                      Suggested start: {plan.startResolution}
                    </p>
                  )}
                </fieldset>
              </>
            )}

            {mode === "export" && renderExportSection("build-export")}

            <div className="dialog-actions">
              {state.kind === "error" ? (
                <>
                  <button
                    type="button"
                    data-testid="build-export-back-btn"
                    onClick={onBack}
                  >
                    Back
                  </button>
                  <button
                    type="button"
                    className="primary"
                    data-testid="build-export-retry-btn"
                    disabled={state.args === null}
                    onClick={onRetry}
                  >
                    Retry
                  </button>
                </>
              ) : null}
              <button
                type="button"
                onClick={onCancel}
                data-testid="build-export-cancel-btn"
              >
                Cancel
              </button>
              {mode === "build" && (
                <button
                  type="button"
                  className="primary"
                  aria-label="Prepare build package download — this page builds and launches nothing; it downloads the package and the exact native Build and Run command to run in a terminal"
                  aria-describedby="build-export-no-host-hint"
                  disabled={confirmDisabled}
                  data-testid="build-export-confirm-btn"
                  onClick={() => onConfirm(confirmArgs())}
                >
                  Prepare build package download
                </button>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
