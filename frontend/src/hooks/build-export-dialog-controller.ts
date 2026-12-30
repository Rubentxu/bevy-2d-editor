import {
  buildExportResultInfo,
  BuildExportCancelledError,
  type BuildBuildExportPackageOptions,
  type BuildExportConfirmArgs,
  type BuildExportDialogState,
  type BuildExportMode,
  type BuildExportPackage,
  type BuildExportPlan,
  type BuildExportResultInfo,
} from "../services/build-export-handoff";

/**
 * Build/Export dialog control extracted from `useSceneHandlers`
 * (TASK-692, R25-22). The hook used to inline this state machine
 * between the save handlers and the scene-navigation handlers;
 * the controller now owns it whole — dialog state, flight token,
 * last plan/args for Back/Retry — and the hook only wires it to
 * React (`useSyncExternalStore`) plus the two things that stay
 * outside this change: the play-mode open guard and
 * `handleBuildExportLocate` (scene navigation, which closes the
 * dialog through `cancel()`).
 *
 * Mode is distinguished end to end: every state carries the
 * `BuildExportMode` it was opened/continued with, and every
 * user-facing text derives from `buildExportDialogTitle(mode)`.
 * The pre-extraction hook announced every failure as
 * "Build Game failed: …" (old line 1774) even in Export mode;
 * that wording bug dies here because the toast is built from the
 * flight's own mode, not a hard-coded label.
 *
 * Flight token (unchanged semantics): `open` / `confirm` /
 * `cancelPhase` / `back` start a new flight (`++token`);
 * `cancel` invalidates the running flight (`token += 1`) and
 * closes. Every asynchronous settle — plan load, package build,
 * phase callback, failure — checks the token before publishing,
 * so a response that lands after cancellation neither reopens
 * the dialog nor downloads/toasts. The package builder also
 * gets `isCancelled` bound to the same check.
 *
 * Same honesty contract as TASK-581/586: confirming prepares ONE
 * precise revision as a downloadable package; nothing is built,
 * launched or connected here. OPFS access, the download trigger
 * and toasts are injected deps, so this logic is proven headless
 * by `build-export-dialog-controller.test.ts` (the repo has no
 * hook-rendering harness) against the exact object the hook wires.
 *
 * TASK-791: every confirm flight carries one generated
 * `operationId` (working → done/error), and the last successful
 * result is retained as `previousResult` on later errors, so a
 * failed rebuild cannot erase the previous package's identity.
 */

export type BuildExportToastSeverity = "success" | "warning" | "error" | "info";

export interface BuildExportDialogDeps {
  /** Load the live read-only plan from OPFS; throws on failure. */
  planFromOpfs: () => Promise<BuildExportPlan>;
  /** Prepare the downloadable package for one precise revision. */
  buildPackage: (
    options: BuildBuildExportPackageOptions,
  ) => Promise<BuildExportPackage>;
  /** Trigger the browser download of a prepared package. */
  downloadPackage: (pkg: BuildExportPackage) => void;
  addToast: (message: string, severity?: BuildExportToastSeverity) => unknown;
  /** Test seam (`__be586PhaseDelayMs`), read fresh per confirm. */
  getPhaseDelayMs?: () => number;
  /**
   * Operation-id generator for one preparation flight
   * (TASK-791 AC1: the dialog tracks preparation → cancellation
   * → verification by this id). Defaults to the webmcp-build
   * session shape (`op_<time>_<rand>`); injectable for proofs.
   */
  generateOperationId?: () => string;
}

function defaultOperationId(): string {
  return `op_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`;
}

/** Dialog title for a mode — the one place the label is decided. */
export function buildExportDialogTitle(mode: BuildExportMode): string {
  return mode === "export" ? "Export Game" : "Build Game";
}

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export class BuildExportDialogController {
  private state: BuildExportDialogState = { kind: "closed" };
  private readonly listeners = new Set<() => void>();
  private readonly deps: BuildExportDialogDeps;
  private token = 0;
  private mode: BuildExportMode = "build";
  private lastPlan: BuildExportPlan | null = null;
  private lastArgs: BuildExportConfirmArgs | null = null;
  /** TASK-791 AC3: last downloaded package, kept across failures. */
  private lastResult: BuildExportResultInfo | null = null;

  constructor(deps: BuildExportDialogDeps) {
    this.deps = deps;
  }

  getSnapshot = (): BuildExportDialogState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private publish(next: BuildExportDialogState): void {
    this.state = next;
    for (const listener of this.listeners) listener();
  }

  private isCurrent(token: number): boolean {
    return token === this.token;
  }

  private async reloadPlan(
    mode: BuildExportMode,
    token: number,
  ): Promise<void> {
    const plan = await this.deps.planFromOpfs();
    if (!this.isCurrent(token)) return;
    this.lastPlan = plan;
    this.publish({ kind: "choose", mode, plan });
  }

  /** Open the dialog in `mode` and load its plan (error → error state). */
  open = (mode: BuildExportMode): void => {
    const token = ++this.token;
    this.mode = mode;
    void (async () => {
      try {
        await this.reloadPlan(mode, token);
      } catch (e) {
        if (!this.isCurrent(token)) return;
        this.publish({
          kind: "error",
          mode,
          message: errorMessage(e),
          args: null,
          operationId: null,
          previousResult: this.lastResult,
        });
      }
    })();
  };

  /** Prepare the package for the reviewed plan, streaming phases. */
  confirm = async (args: BuildExportConfirmArgs): Promise<void> => {
    const token = ++this.token;
    const mode = this.mode;
    this.lastArgs = args;
    // TASK-791 AC1: one operation id names this whole flight —
    // working phases, cancellation, done and error all carry
    // it, so the dialog (and a log quoting it) follows the same
    // build end to end.
    const operationId = (this.deps.generateOperationId ?? defaultOperationId)();
    this.publish({
      kind: "working",
      mode,
      phase: "collect",
      phaseIndex: 0,
      args,
      operationId,
    });
    try {
      const pkg = await this.deps.buildPackage({
        mode,
        profile: args.profile,
        target: args.target,
        destination: args.destination,
        startScenePath: args.startScenePath,
        openedFingerprint: this.lastPlan?.fingerprint ?? null,
        phaseDelayMs: this.deps.getPhaseDelayMs?.() ?? 0,
        isCancelled: () => !this.isCurrent(token),
        onPhase: (phase, phaseIndex) => {
          if (this.isCurrent(token)) {
            this.publish({
              kind: "working",
              mode,
              phase,
              phaseIndex,
              args,
              operationId,
            });
          }
        },
      });
      if (!this.isCurrent(token)) return;
      this.deps.downloadPackage(pkg);
      const result = buildExportResultInfo(pkg, operationId);
      this.lastResult = result;
      this.publish({ kind: "done", result });
      this.deps.addToast(
        `${buildExportDialogTitle(mode)} package downloaded (${pkg.manifest.files.length} file(s), start ${pkg.startScenePath ?? "?"}) — run the build command to create and launch the game yourself. Nothing was built or launched here.`,
        "success",
      );
    } catch (e) {
      if (!this.isCurrent(token)) return;
      if (e instanceof BuildExportCancelledError) {
        if (this.lastPlan) {
          this.publish({ kind: "choose", mode, plan: this.lastPlan });
        }
        return;
      }
      const message = errorMessage(e);
      // TASK-791 AC3: the failed flight's id rides the error,
      // and the last successful package stays referenced —
      // a failed rebuild downloads nothing new and must not
      // erase the previous package's identity.
      this.publish({
        kind: "error",
        mode,
        message,
        args,
        operationId,
        previousResult: this.lastResult,
      });
      this.deps.addToast(
        `${buildExportDialogTitle(mode)} failed: ${message}`,
        "error",
      );
    }
  };

  /** Close with zero effects; a late settle can no longer publish. */
  cancel = (): void => {
    this.token += 1;
    this.publish({ kind: "closed" });
  };

  /** Abort a running preparation and return to the choice screen. */
  cancelPhase = (): void => {
    const token = ++this.token;
    const mode = this.mode;
    if (this.lastPlan) {
      this.publish({ kind: "choose", mode, plan: this.lastPlan });
    }
    this.deps.addToast(
      `${buildExportDialogTitle(mode)} preparation cancelled — nothing was downloaded.`,
      "warning",
    );
    void this.reloadPlan(mode, token).catch(() => undefined);
  };

  /** Error → back to the choice screen (fresh plan, same mode). */
  back = async (): Promise<void> => {
    const token = ++this.token;
    const mode = this.mode;
    try {
      await this.reloadPlan(mode, token);
    } catch (e) {
      if (!this.isCurrent(token)) return;
      this.publish({
        kind: "error",
        mode,
        message: errorMessage(e),
        args: this.lastArgs,
        operationId: null,
        previousResult: this.lastResult,
      });
    }
  };

  /** Error → re-run the failed preparation, or back if none ran. */
  retry = async (): Promise<void> => {
    if (this.lastArgs) {
      await this.confirm(this.lastArgs);
    } else {
      await this.back();
    }
  };
}
