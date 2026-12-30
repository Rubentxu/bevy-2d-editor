/**
 * Headless node proof for the Build/Export dialog control
 * (TASK-692, R25-22). Bundled and run by the shared TASK-403 Node
 * runner (`node tools/pipeline-inventory/node-proofs.mjs`), same
 * harness as `code-file-list-controller.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is a React hook and this repo
 * has no hook-rendering harness. The dialog state machine, flight
 * token and mode-aware wording used to be inlined in that hook
 * (where an Export failure was announced as "Build Game failed",
 * old line 1774); they now live in `BuildExportDialogController`
 * — the exact object the hook wires via `useSyncExternalStore` —
 * so the guarantees are proven here with deferred service fakes.
 * Save and scene navigation stay in the hook and are untouched by
 * this proof (Locate keeps its navigation; see TASK-692).
 *
 * Scenarios (AC1/AC2):
 * - title: `buildExportDialogTitle` names each modality, and the
 *   success/failure/cancel-phase toasts are built from the
 *   flight's own mode (Export failure ≠ "Build Game failed")
 * - late response after cancel: a plan load, a package resolve
 *   and a package reject that settle after `cancel()` — or after
 *   `cancelPhase()` — publish nothing: the dialog stays closed
 *   (or on the choice screen), downloads nothing, toasts nothing
 * - recovery per modality: an Export error keeps mode+args so
 *   Retry re-runs Export to `done`; a Build error keeps mode so
 *   Back reloads the Build plan; an open failure with no args
 *   recovers through Retry → Back → `choose`
 * - the `BuildExportCancelledError` path still returns to the
 *   choice screen in the same mode without an error toast
 */

import {
  BuildExportCancelledError,
  type BuildExportConfirmArgs,
  type BuildExportDialogState,
  type BuildExportMode,
  type BuildExportPackage,
  type BuildExportPlan,
} from "../services/build-export-handoff";
import {
  buildExportDialogTitle,
  BuildExportDialogController,
} from "./build-export-dialog-controller";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

async function flush(): Promise<void> {
  for (let i = 0; i < 5; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
}

// ── deferred service fakes ───────────────────────────────────────────

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (e: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const ARGS: BuildExportConfirmArgs = {
  profile: "release",
  target: "native",
  destination: "dist/games/game",
  startScenePath: "scenes/main.scene.json",
};

function fakePlan(): BuildExportPlan {
  return { fingerprint: "fp-1" } as unknown as BuildExportPlan;
}

function fakePackage(mode: BuildExportMode): BuildExportPackage {
  return {
    zipBytes: new Uint8Array([1, 2, 3]),
    manifest: {
      mode,
      projectName: "demo",
      projectVersion: "1.0.0",
      iconPath: null,
      startResolution: "1280x720",
      files: [{ path: "project.json" }, { path: "scenes/main.scene.json" }],
      estimateBytes: 3,
      fingerprintBefore: "fp-1",
      fingerprintAfter: "fp-1",
    },
    profile: ARGS.profile,
    target: ARGS.target,
    destination: ARGS.destination,
    startScenePath: ARGS.startScenePath,
    changedDuringBuild: false,
    changedSinceOpened: false,
    packageSha256: "abc",
    downloadName: "bevy2d-build-export.zip",
    commands: {},
    plan: fakePlan(),
  } as unknown as BuildExportPackage;
}

interface Harness {
  controller: BuildExportDialogController;
  toasts: Array<{ message: string; severity?: string }>;
  downloads: BuildExportPackage[];
  planCalls: () => number;
}

function makeController(overrides: {
  planFromOpfs?: () => Promise<BuildExportPlan>;
  buildPackage?: (d: Deferred<BuildExportPackage>) => void;
  generateOperationId?: () => string;
}): Harness {
  const toasts: Harness["toasts"] = [];
  const downloads: BuildExportPackage[] = [];
  let plans = 0;
  let opSeq = 0;
  const controller = new BuildExportDialogController({
    generateOperationId:
      overrides.generateOperationId ?? (() => `op-test-${++opSeq}`),
    planFromOpfs: () => {
      plans += 1;
      return overrides.planFromOpfs
        ? overrides.planFromOpfs()
        : Promise.resolve(fakePlan());
    },
    buildPackage: () => {
      // One fresh deferred per flight, so a retry can settle anew.
      const pkg = deferred<BuildExportPackage>();
      overrides.buildPackage?.(pkg);
      return pkg.promise;
    },
    downloadPackage: (p) => {
      downloads.push(p);
    },
    addToast: (message, severity) => {
      toasts.push({ message, severity });
      return "toast-id";
    },
  });
  return { controller, toasts, downloads, planCalls: () => plans };
}

function kind(state: BuildExportDialogState): string {
  return state.kind;
}

function modeOf(state: BuildExportDialogState): string | null {
  if (state.kind === "done") return state.result.mode;
  if (state.kind === "closed") return null;
  return state.mode;
}

// ── scenarios ────────────────────────────────────────────────────────

async function main(): Promise<void> {
  // Title per modality (AC2).
  eq(buildExportDialogTitle("build"), "Build Game", "build title");
  eq(buildExportDialogTitle("export"), "Export Game", "export title");

  // Open distinguishes the mode in the choice state (AC1).
  {
    const h = makeController({});
    h.controller.open("export");
    await flush();
    eq(kind(h.controller.getSnapshot()), "choose", "export opens to choose");
    eq(
      modeOf(h.controller.getSnapshot()),
      "export",
      "choose keeps export mode",
    );
  }

  // Late plan after cancel does not reopen (AC1).
  {
    const plan = deferred<BuildExportPlan>();
    const h = makeController({ planFromOpfs: () => plan.promise });
    h.controller.open("build");
    h.controller.cancel();
    plan.resolve(fakePlan());
    await flush();
    eq(
      kind(h.controller.getSnapshot()),
      "closed",
      "late plan after cancel stays closed",
    );
    eq(h.toasts.length, 0, "late plan after cancel toasts nothing");
  }

  // Build success: phases stream, download fires, toast names Build (AC2).
  {
    const h = makeController({
      buildPackage: (pkg) => {
        queueMicrotask(() => pkg.resolve(fakePackage("build")));
      },
    });
    h.controller.open("build");
    await flush();
    const done = h.controller.confirm(ARGS);
    eq(kind(h.controller.getSnapshot()), "working", "confirm enters working");
    await done;
    const state = h.controller.getSnapshot();
    eq(kind(state), "done", "build confirm completes to done");
    eq(modeOf(state), "build", "done result is build mode");
    eq(h.downloads.length, 1, "build success downloads once");
    check(
      h.toasts.some((t) =>
        t.message.startsWith("Build Game package downloaded (2 file(s)"),
      ),
      "build success toast names Build Game",
    );
  }

  // Export failure is announced as Export (AC2 regression: the old
  // hook hard-coded "Build Game failed") and Retry recovers Export.
  {
    let attempt = 0;
    const h = makeController({
      buildPackage: (pkg) => {
        attempt += 1;
        if (attempt === 1) {
          queueMicrotask(() => pkg.reject(new Error("boom")));
        } else {
          queueMicrotask(() => pkg.resolve(fakePackage("export")));
        }
      },
    });
    h.controller.open("export");
    await flush();
    await h.controller.confirm(ARGS);
    const errState = h.controller.getSnapshot();
    eq(kind(errState), "error", "export failure lands in error");
    eq(modeOf(errState), "export", "export error keeps export mode");
    eq(
      errState.kind === "error" ? errState.args : null,
      ARGS,
      "export error keeps the confirm args for retry",
    );
    eq(
      h.toasts.map((t) => t.message),
      ["Export Game failed: boom"],
      "export failure toast says Export Game, not Build",
    );
    eq(h.downloads.length, 0, "failed export downloads nothing");
    await h.controller.retry();
    const doneState = h.controller.getSnapshot();
    eq(kind(doneState), "done", "export retry recovers to done");
    eq(modeOf(doneState), "export", "export retry stays in export mode");
    eq(h.downloads.length, 1, "export retry downloads once");
    check(
      h.toasts.some((t) =>
        t.message.startsWith("Export Game package downloaded"),
      ),
      "export success toast names Export Game",
    );
  }

  // Build failure announced as Build; Back recovers to Build choose (AC2).
  {
    const h = makeController({
      buildPackage: (pkg) => {
        queueMicrotask(() => pkg.reject(new Error("nope")));
      },
    });
    h.controller.open("build");
    await flush();
    await h.controller.confirm(ARGS);
    eq(
      h.toasts.map((t) => t.message),
      ["Build Game failed: nope"],
      "build failure toast says Build Game",
    );
    await h.controller.back();
    eq(
      kind(h.controller.getSnapshot()),
      "choose",
      "build back returns to choose",
    );
    eq(
      modeOf(h.controller.getSnapshot()),
      "build",
      "build back keeps build mode",
    );
  }

  // Late resolve/reject after cancel never reopen or toast (AC1).
  {
    const box: {
      settle?: (p: BuildExportPackage) => void;
      fail?: (e: unknown) => void;
    } = {};
    const h = makeController({
      buildPackage: (d) => {
        box.settle = (p) => d.resolve(p);
        box.fail = (e) => d.reject(e);
      },
    });
    h.controller.open("build");
    await flush();
    const flight = h.controller.confirm(ARGS);
    h.controller.cancel();
    box.settle?.(fakePackage("build"));
    await flight;
    eq(
      kind(h.controller.getSnapshot()),
      "closed",
      "late resolve after cancel stays closed",
    );
    eq(h.downloads.length, 0, "late resolve after cancel downloads nothing");
    eq(h.toasts.length, 0, "late resolve after cancel toasts nothing");

    const flight2 = h.controller.confirm(ARGS);
    h.controller.cancel();
    box.fail?.(new Error("late boom"));
    await flight2;
    eq(
      kind(h.controller.getSnapshot()),
      "closed",
      "late reject after cancel stays closed",
    );
    eq(h.toasts.length, 0, "late reject after cancel toasts nothing");
  }

  // Cancel-phase: back to choice in the same mode; the abandoned
  // flight settling afterwards changes nothing (AC1/AC2).
  {
    const box: { settle?: (p: BuildExportPackage) => void } = {};
    const h = makeController({
      buildPackage: (d) => {
        box.settle = (p) => d.resolve(p);
      },
    });
    h.controller.open("export");
    await flush();
    const flight = h.controller.confirm(ARGS);
    h.controller.cancelPhase();
    eq(
      kind(h.controller.getSnapshot()),
      "choose",
      "cancel-phase returns to choose",
    );
    eq(
      modeOf(h.controller.getSnapshot()),
      "export",
      "cancel-phase keeps export mode",
    );
    eq(
      h.toasts.map((t) => `${t.severity}:${t.message}`),
      ["warning:Export Game preparation cancelled — nothing was downloaded."],
      "cancel-phase toast names Export Game",
    );
    box.settle?.(fakePackage("export"));
    await flight;
    await flush();
    eq(
      kind(h.controller.getSnapshot()),
      "choose",
      "abandoned flight does not reopen after cancel-phase",
    );
    eq(h.downloads.length, 0, "abandoned flight downloads nothing");
  }

  // Builder-side cancellation returns to choose in the same mode,
  // with no error toast (pre-existing path, preserved).
  {
    const h = makeController({
      buildPackage: (pkg) => {
        queueMicrotask(() => pkg.reject(new BuildExportCancelledError()));
      },
    });
    h.controller.open("export");
    await flush();
    await h.controller.confirm(ARGS);
    eq(
      kind(h.controller.getSnapshot()),
      "choose",
      "builder cancel returns to choose",
    );
    eq(
      modeOf(h.controller.getSnapshot()),
      "export",
      "builder cancel keeps export mode",
    );
    eq(h.toasts.length, 0, "builder cancel toasts no error");
  }

  // Open failure (no args yet): Retry falls back to Back and
  // recovers to choose in the opened mode (AC2 recovery).
  {
    let plans = 0;
    const h = makeController({
      planFromOpfs: () => {
        plans += 1;
        return plans === 1
          ? Promise.reject(new Error("opfs down"))
          : Promise.resolve(fakePlan());
      },
    });
    h.controller.open("export");
    await flush();
    const errState = h.controller.getSnapshot();
    eq(kind(errState), "error", "open failure lands in error");
    eq(modeOf(errState), "export", "open failure keeps export mode");
    await h.controller.retry();
    eq(
      kind(h.controller.getSnapshot()),
      "choose",
      "retry without args recovers via back",
    );
    eq(
      modeOf(h.controller.getSnapshot()),
      "export",
      "retry recovery keeps export mode",
    );
  }

  // TASK-791 AC1/AC3: one operation id per flight, visible in
  // working and done; a later failure keeps that flight's id
  // AND preserves the previous successful package reference.
  {
    let attempt = 0;
    const h = makeController({
      buildPackage: (pkg) => {
        attempt += 1;
        if (attempt === 1) {
          queueMicrotask(() => pkg.resolve(fakePackage("build")));
        } else {
          queueMicrotask(() => pkg.reject(new Error("controlled 791 failure")));
        }
      },
    });
    h.controller.open("build");
    await flush();
    const flight = h.controller.confirm(ARGS);
    const working = h.controller.getSnapshot();
    eq(
      working.kind === "working" ? working.operationId : null,
      "op-test-1",
      "791: working flight carries its operation id",
    );
    await flight;
    const doneState = h.controller.getSnapshot();
    eq(
      doneState.kind === "done" ? doneState.result.operationId : null,
      "op-test-1",
      "791: done result carries the same operation id",
    );
    eq(
      doneState.kind === "done" ? doneState.result.packageSha256 : null,
      "abc",
      "791: done result kept for preservation",
    ); // fakePackage sha
    h.controller.cancel();
    h.controller.open("build");
    await flush();
    await h.controller.confirm(ARGS);
    const errState = h.controller.getSnapshot();
    eq(kind(errState), "error", "791: second flight fails to error");
    eq(
      errState.kind === "error" ? errState.operationId : null,
      "op-test-2",
      "791: error carries the FAILED flight's operation id",
    );
    eq(
      errState.kind === "error"
        ? errState.previousResult?.operationId
        : null,
      "op-test-1",
      "791: previous result preserved with its own operation id",
    );
    eq(
      errState.kind === "error"
        ? errState.previousResult?.packageSha256
        : null,
      "abc",
      "791: previous package sha256 preserved after failure",
    );
    eq(
      h.downloads.length,
      1,
      "791: failed flight downloaded nothing new (previous kept)",
    );
  }

  console.log(`\nAll ${assertions} assertions passed.`);
}

void main();
