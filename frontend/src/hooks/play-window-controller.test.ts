/**
 * Headless node proof for the native-window handoff control
 * (TASK-733, R26 b15; originally TASK-581). Bundled and run by
 * the shared TASK-403 Node runner, same harness as
 * `build-export-dialog-controller.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is a React hook and this repo
 * has no hook-rendering harness. The play-window dialog state,
 * flight token and save-first routing used to be inlined in that
 * hook; they now live in `PlayWindowController` — the exact
 * object the hook wires — so the guarantees are proven here
 * against deferred fakes. The handoff package builder itself is
 * proven by `play-window-handoff.test.ts`.
 *
 * Scenarios:
 * - open: refused with a cause while the integrated preview runs;
 *   otherwise the choice screen in the requested mode
 * - snapshot confirm: raw snapshot normalized (string/object),
 *   missing snapshot → typed error state + toast; success →
 *   download, done state, "nothing was launched" toast
 * - flights: a build settling after cancel publishes nothing;
 *   naming-modal cancel (`invalidateFlight`) suppresses a later
 *   after-save build; back from error returns to choose
 * - save-first: registered scene saves (receipt path), then
 *   builds `saved-after-save`; refused save → error state, no
 *   build; provisional scene → after-save offer + modal, and
 *   `buildAfterSave` builds the saved revision
 */

import type {
  BuildPlayWindowPackageOptions,
  PlayWindowPackage,
} from "../services/play-window-handoff";
import {
  PlayWindowController,
  type PlayWindowDeps,
} from "./play-window-controller";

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
    throw new Error(
      `assertion failed: ${label}\n  actual:   ${a}\n  expected: ${e}`,
    );
  }
  console.log(`ok ${assertions} - ${label}`);
}

interface Toast {
  message: string;
  severity: string | undefined;
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function fakePackage(
  overrides: Partial<PlayWindowPackage> = {},
): PlayWindowPackage {
  return {
    manifest: {
      format: "bevy2d-play-window-handoff",
      version: 1,
      mode: "current-scene",
      revision: "snapshot",
      scenePath: "scenes/Alpha.scene.json",
      startResolution: "direct",
      codeDraft: null,
      excluded: [],
    },
    zipBytes: new Uint8Array([1, 2, 3]),
    downloadName: "bevy2d-play-window.zip",
    scenePath: "scenes/Alpha.scene.json",
    sceneId: "Alpha",
    sceneName: "Alpha",
    fileCount: 3,
    ...overrides,
  } as unknown as PlayWindowPackage;
}

interface Harness {
  controller: PlayWindowController;
  toasts: Toast[];
  built: BuildPlayWindowPackageOptions[];
  downloaded: PlayWindowPackage[];
  savedNames: string[];
  afterSaveOffers: string[];
  modalsOpened: number;
  afterSaveCancels: number;
}

function makeController(tweak: Partial<PlayWindowDeps> = {}): Harness {
  const toasts: Toast[] = [];
  const built: BuildPlayWindowPackageOptions[] = [];
  const downloaded: PlayWindowPackage[] = [];
  const savedNames: string[] = [];
  const afterSaveOffers: string[] = [];
  const harness: Harness = {
    controller: undefined as unknown as PlayWindowController,
    toasts,
    built,
    downloaded,
    savedNames,
    afterSaveOffers,
    modalsOpened: 0,
    afterSaveCancels: 0,
  };
  const deps: PlayWindowDeps = {
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    isPlayModeActive: () => false,
    getSceneSnapshotRaw: () => "{}",
    getCodeDraft: () => null,
    getScenesSnapshot: () => ({
      scenes: [{ id: "Alpha", name: "Alpha" }],
      currentId: "Alpha",
    }),
    buildPackage: async (opts) => {
      built.push(opts);
      return fakePackage();
    },
    downloadPackage: (pkg) => {
      downloaded.push(pkg);
    },
    saveSceneByName: async (name) => {
      savedNames.push(name);
      return true;
    },
    offerAfterSavePlayWindow: (mode) => {
      afterSaveOffers.push(mode);
    },
    cancelAfterSavePlayWindow: () => {
      harness.afterSaveCancels += 1;
    },
    openSaveModal: () => {
      harness.modalsOpened += 1;
    },
    ...tweak,
  };
  harness.controller = new PlayWindowController(deps);
  return harness;
}

async function main(): Promise<void> {
  // ── open: refused while preview runs ───────────────────────────
  {
    const { controller, toasts } = makeController({
      isPlayModeActive: () => true,
    });
    controller.open("current-scene");
    eq(
      controller.getSnapshot(),
      { kind: "closed" },
      "open: play mode refuses and stays closed",
    );
    check(
      toasts[0].severity === "warning" &&
        toasts[0].message.startsWith("Stop the integrated preview first"),
      "open: refusal keeps the stop-first warning",
    );
  }

  // ── open: choice screen ────────────────────────────────────────
  {
    const { controller, toasts } = makeController();
    controller.open("project-start");
    eq(
      controller.getSnapshot(),
      { kind: "choose", mode: "project-start" },
      "open: editing document opens the choice screen in mode",
    );
    eq(toasts, [], "open: success is silent");
  }

  // ── snapshot confirm: object raw normalized, draft folded ──────
  {
    const h = makeController({
      getSceneSnapshotRaw: () => ({ entities: [] }),
      getCodeDraft: () => ({
        opfsPath: "sources/main.rs",
        content: "draft!",
        dirty: true,
      }),
    });
    h.controller.open("current-scene");
    await h.controller.confirm({ mode: "current-scene", choice: "snapshot" });
    check(h.built.length === 1, "snapshot: exactly one package built");
    eq(h.built[0].revision, "snapshot", "snapshot: revision is snapshot");
    eq(
      h.built[0].snapshotSceneJson,
      '{"entities":[]}',
      "snapshot: object raw is stringified",
    );
    eq(
      h.built[0].codeDraft?.opfsPath,
      "sources/main.rs",
      "snapshot: dirty draft folded into the package",
    );
    eq(
      h.built[0].currentSceneName,
      "Alpha",
      "snapshot: current scene name resolved",
    );
    check(h.downloaded.length === 1, "snapshot: package downloaded once");
    const state = h.controller.getSnapshot();
    check(state.kind === "done", "snapshot: dialog lands in done state");
    check(
      h.toasts.some(
        (t) =>
          t.severity === "success" &&
          t.message.includes("Nothing was launched."),
      ),
      "snapshot: success toast says nothing was launched",
    );
  }

  // ── snapshot confirm: no document available ────────────────────
  {
    const h = makeController({ getSceneSnapshotRaw: () => null });
    h.controller.open("current-scene");
    await h.controller.confirm({ mode: "current-scene", choice: "snapshot" });
    eq(h.built, [], "snapshot missing: no package built");
    eq(h.downloaded, [], "snapshot missing: nothing downloaded");
    const state = h.controller.getSnapshot();
    check(
      state.kind === "error" &&
        state.message.includes("No current scene document is available"),
      "snapshot missing: typed error state names the cause",
    );
    check(
      h.toasts.some(
        (t) =>
          t.severity === "error" &&
          t.message.startsWith("Play in native window failed:"),
      ),
      "snapshot missing: error toast keeps the legacy prefix",
    );
    h.controller.back();
    eq(
      h.controller.getSnapshot(),
      { kind: "choose", mode: "current-scene" },
      "back: error returns to the choice screen in the same mode",
    );
  }

  // ── flight: cancel suppresses a late build ─────────────────────
  {
    const gate = deferred<PlayWindowPackage>();
    const h = makeController({
      buildPackage: async (opts) => {
        h.built.push(opts);
        return gate.promise;
      },
    });
    h.controller.open("current-scene");
    const flight = h.controller.confirm({
      mode: "current-scene",
      choice: "saved",
    });
    eq(
      h.controller.getSnapshot(),
      { kind: "working", mode: "current-scene" },
      "flight: confirm enters working state",
    );
    h.controller.cancel();
    gate.resolve(fakePackage());
    await flight;
    eq(
      h.controller.getSnapshot(),
      { kind: "closed" },
      "flight: late settle after cancel publishes nothing",
    );
    eq(h.downloaded, [], "flight: late settle downloads nothing");
    eq(h.toasts, [], "flight: late settle toasts nothing");
    check(
      h.afterSaveCancels === 1,
      "flight: cancel also drops a deferred after-save intent",
    );
  }

  // ── save-first: registered scene saves then builds ─────────────
  {
    const h = makeController();
    h.controller.open("current-scene");
    await h.controller.confirm({ mode: "current-scene", choice: "save-first" });
    eq(
      h.savedNames,
      ["Alpha"],
      "save-first: registered scene saves under its own name",
    );
    eq(
      h.built[0]?.revision,
      "saved-after-save",
      "save-first: package built from the saved revision",
    );
    check(
      h.controller.getSnapshot().kind === "done",
      "save-first: lands in done state",
    );
  }

  // ── save-first: refused save builds nothing ────────────────────
  {
    const h = makeController({ saveSceneByName: async () => false });
    h.controller.open("current-scene");
    await h.controller.confirm({ mode: "current-scene", choice: "save-first" });
    eq(h.built, [], "save-first refused: no package built");
    const state = h.controller.getSnapshot();
    check(
      state.kind === "error" &&
        state.message.includes("The save did not confirm"),
      "save-first refused: error state explains no package was built",
    );
  }

  // ── save-first: provisional scene defers to the naming modal ───
  {
    const h = makeController({
      getScenesSnapshot: () => ({
        scenes: [{ id: "tmp", name: "Untitled", provisional: true }],
        currentId: "tmp",
      }),
    });
    h.controller.open("project-start");
    await h.controller.confirm({ mode: "project-start", choice: "save-first" });
    eq(
      h.built,
      [],
      "save-first provisional: nothing built before the naming save",
    );
    eq(
      h.afterSaveOffers,
      ["project-start"],
      "save-first provisional: after-save intent offered with mode",
    );
    eq(
      h.controller.getSnapshot(),
      { kind: "closed" },
      "save-first provisional: dialog closes behind the modal",
    );
    check(h.modalsOpened === 1, "save-first provisional: naming modal opened");
    await h.controller.buildAfterSave("project-start");
    eq(
      h.built[0]?.revision,
      "saved-after-save",
      "after-save: builds the just-saved revision",
    );
    eq(
      h.built[0]?.mode,
      "project-start",
      "after-save: mode travels with the deferred intent",
    );
    check(
      h.controller.getSnapshot().kind === "done",
      "after-save: lands in done state",
    );
  }

  // ── naming-modal cancel invalidates a build in flight ──────────
  // (The after-save *call* itself is gate-guarded in the hook —
  // TASK-720 claim — exactly as before the extraction; the token
  // bump is what suppresses a build already running when Cancel
  // lands, mirroring the pre-extraction `playWindowTokenRef`.)
  {
    const gate = deferred<PlayWindowPackage>();
    const h = makeController({
      buildPackage: async (opts) => {
        h.built.push(opts);
        return gate.promise;
      },
    });
    const flight = h.controller.buildAfterSave("current-scene");
    h.controller.invalidateFlight();
    gate.resolve(fakePackage());
    await flight;
    eq(
      h.downloaded,
      [],
      "naming cancel: in-flight after-save build suppressed",
    );
    eq(h.toasts, [], "naming cancel: suppressed build toasts nothing");
    eq(
      h.controller.getSnapshot(),
      { kind: "closed" },
      "naming cancel: dialog stays closed",
    );
  }

  console.log(`play-window-controller proof: ${assertions} assertions PASS`);
}

void main();
