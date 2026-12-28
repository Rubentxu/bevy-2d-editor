/**
 * Headless node proof for the document lifecycle workflows
 * (TASK-733, R26 b15). Bundled and run by the shared TASK-403 Node
 * runner, same harness as `build-export-dialog-controller.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is a React hook and this repo
 * has no hook-rendering harness. The receipt-confirmed save, the
 * `load_project` reload, the sample open and the backup restore
 * sequence used to be inlined in that hook; they now live in
 * `DocumentLifecycleController` — the exact object the hook wires
 * — so the semantics (typed save refusals, coded no-saved-project
 * branch, TASK-512 selection/generation guard on reload) are
 * proven here against deferred fakes.
 *
 * Scenarios:
 * - save: confirmed receipt → scene refresh + success; write
 *   throw, receipt-mismatch, draft-advanced, dirty-after-save and
 *   stale observation → false with the typed cause, no refresh
 * - load: success runs load → refreshes → generation bump, and
 *   clears selection only when it did not move in flight;
 *   coded absence opens the empty state (no error toast); other
 *   coded failure keeps the error toast with the typed message
 * - sample: mount failure joins errors and never loads; success
 *   loads, refreshes, bumps and toasts the label; load failure
 *   surfaces the typed cause
 * - restore: quota → write → rehydrate → reload, leaves replaced
 *   documents to scene mode, toasts counts (draft/stale notes);
 *   failure toasts and writes nothing further
 */

import type { SceneListObservation } from "./useScenes";
import type { SelectionIntentSnapshot } from "./scene-state-controller";
import type { ValidatedBackup } from "../services/project-backup";
import {
  DocumentLifecycleController,
  isNoSavedProjectError,
  loadErrorMessage,
  type DocumentLifecycleDeps,
} from "./document-lifecycle-controller";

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

const INTENT = {
  documentId: "scene-a",
  selectedIds: ["e1"],
  documentGeneration: 3,
  selectionGeneration: 5,
} as unknown as SelectionIntentSnapshot;

function observation(
  overrides: Partial<SceneListObservation> = {},
): SceneListObservation {
  return {
    scenes: [{ id: "Alpha", name: "Alpha", is_dirty: false, is_active: true }],
    currentId: "Alpha",
    currentKind: "registered",
    error: null,
    stale: false,
    ...overrides,
  };
}

function receipt(
  overrides: Record<string, unknown> = {},
): Awaited<ReturnType<DocumentLifecycleDeps["saveScene"]>> {
  return {
    path: "scenes/Alpha.scene.json",
    name: "Alpha",
    sceneId: "Alpha",
    persistedRevision: 7,
    currentRevision: 7,
    currentSceneId: "Alpha",
    focusState: "current",
    ...overrides,
  } as Awaited<ReturnType<DocumentLifecycleDeps["saveScene"]>>;
}

function makeController(tweak: Partial<DocumentLifecycleDeps> = {}): {
  controller: DocumentLifecycleController;
  events: string[];
  toasts: Toast[];
  savedLogs: string[];
} {
  const events: string[] = [];
  const toasts: Toast[] = [];
  const savedLogs: string[] = [];
  const deps: DocumentLifecycleDeps = {
    saveScene: async () => receipt(),
    refreshScenes: async () => {
      events.push("refreshScenes");
      return observation();
    },
    refreshScene: async () => {
      events.push("refreshScene");
    },
    loadProject: async () => {
      events.push("loadProject");
    },
    mountSample: async () => ({ ok: true, errors: [] }),
    sampleLabel: () => "Platformer Minimal",
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    captureSelectionIntent: () => INTENT,
    selectionMovedSince: () => false,
    bumpDocumentGeneration: () => {
      events.push("bumpGeneration");
    },
    clearSelectionAfterReload: () => {
      events.push("clearSelection");
    },
    onNoSavedProject: () => {
      events.push("noSavedProject");
    },
    logSaved: (path) => {
      savedLogs.push(path);
    },
    ensureStorageQuota: async (bytes) => {
      events.push(`quota:${bytes}`);
    },
    backupPayloadBytes: () => 4242,
    restoreBackupToOpfs: async () => ({ written: 3, deleted: 0 }),
    rehydrateProjectStore: async () => {
      events.push("rehydrate");
    },
    getEditorMode: () => "scene",
    closeAssetDocument: () => {
      events.push("closeAsset");
    },
    clearActiveAssetPath: () => {
      events.push("clearAssetPath");
    },
    setEditorMode: (mode) => {
      events.push(`mode:${mode}`);
    },
    ...tweak,
  };
  return {
    controller: new DocumentLifecycleController(deps),
    events,
    toasts,
    savedLogs,
  };
}

async function main(): Promise<void> {
  // ── save: confirmed receipt ────────────────────────────────────
  {
    const { controller, events, toasts, savedLogs } = makeController();
    const saved = await controller.saveSceneByName("Alpha");
    check(saved === true, "save: confirmed receipt resolves true");
    eq(
      events,
      ["refreshScenes", "refreshScene"],
      "save: list re-observed, then focused document refreshed",
    );
    eq(
      savedLogs,
      ["scenes/Alpha.scene.json"],
      "save: console confirmation carries the receipt path",
    );
    eq(
      toasts,
      [{ message: 'Saved scene "Alpha"', severity: "success" }],
      "save: success toast names the scene",
    );
  }

  // ── save: write throws ─────────────────────────────────────────
  {
    const { controller, events, toasts } = makeController({
      saveScene: async () => {
        throw new Error("disk full");
      },
    });
    const saved = await controller.saveSceneByName("Alpha");
    check(saved === false, "save: write failure resolves false");
    eq(events, [], "save: write failure observes nothing");
    check(
      toasts[0]?.message === "Save failed: Error: disk full" &&
        toasts[0]?.severity === "error",
      "save: write failure keeps the legacy error toast",
    );
  }

  // ── save: typed refusals ───────────────────────────────────────
  const refusals: Array<{
    label: string;
    save?: DocumentLifecycleDeps["saveScene"];
    observe?: Partial<SceneListObservation>;
    causeText: string;
  }> = [
    {
      label: "receipt-mismatch",
      save: async () => receipt({ name: "Beta" }),
      causeText: "persisted receipt does not match",
    },
    {
      label: "draft-advanced",
      save: async () => receipt({ focusState: "advanced", currentRevision: 9 }),
      causeText: "you kept editing during the save",
    },
    {
      label: "dirty-after-save",
      observe: {
        scenes: [
          { id: "Alpha", name: "Alpha", is_dirty: true, is_active: true },
        ],
      },
      causeText: "dirty again — keep editing and save again",
    },
    {
      label: "not-registered",
      observe: { scenes: [] },
      causeText: "no registered scene",
    },
    {
      label: "stale-or-error",
      observe: { error: "read failed", stale: true },
      causeText: "could not be observed (read failed)",
    },
  ];
  for (const refusal of refusals) {
    const { controller, events, toasts } = makeController({
      ...(refusal.save ? { saveScene: refusal.save } : {}),
      refreshScenes: async () => {
        events.push("refreshScenes");
        return observation(refusal.observe ?? {});
      },
    });
    const saved = await controller.saveSceneByName("Alpha");
    check(saved === false, `save refused (${refusal.label}) resolves false`);
    eq(
      events,
      ["refreshScenes"],
      `save refused (${refusal.label}) never refreshes the focused document`,
    );
    check(
      toasts[0]?.severity === "error" &&
        toasts[0]?.message.includes(refusal.causeText),
      `save refused (${refusal.label}) surfaces its typed cause`,
    );
  }

  // ── load: success, selection unmoved ───────────────────────────
  {
    const { controller, events, toasts } = makeController();
    await controller.loadProject();
    eq(
      events,
      [
        "loadProject",
        "refreshScenes",
        "refreshScene",
        "bumpGeneration",
        "clearSelection",
      ],
      "load: reloads, re-observes, bumps generation, clears untouched selection",
    );
    eq(toasts, [], "load: success is silent");
  }

  // ── load: success, selection moved in flight ───────────────────
  {
    const { controller, events } = makeController({
      selectionMovedSince: () => true,
    });
    await controller.loadProject();
    eq(
      events,
      ["loadProject", "refreshScenes", "refreshScene", "bumpGeneration"],
      "load: a selection made during the flight survives the reload",
    );
  }

  // ── load: coded no-saved-project absence ───────────────────────
  {
    const coded = JSON.stringify({
      code: "no_saved_project",
      message: "project.json not found",
    });
    const { controller, events, toasts } = makeController({
      loadProject: async () => {
        // Bridge throws arrive as strings (the typed wire JSON).
        throw coded;
      },
    });
    await controller.loadProject();
    eq(events, ["noSavedProject"], "load: coded absence opens the empty state");
    eq(toasts, [], "load: coded absence is not an error toast");
    check(
      isNoSavedProjectError(coded),
      "absence: coded throw is the typed absence",
    );
    check(
      !isNoSavedProjectError("project.json not found (coded?)"),
      "absence: bare lookalike with different text is not the absence",
    );
    check(
      isNoSavedProjectError(
        JSON.stringify({
          code: "invalid_format",
          message: "project.json not found",
        }),
      ) === false,
      "absence: explicit other code wins over the legacy message",
    );
  }

  // ── load: real failure keeps typed message ─────────────────────
  {
    const coded = JSON.stringify({
      code: "invalid_format",
      message: "corrupt project file",
    });
    const { controller, toasts } = makeController({
      loadProject: async () => {
        throw coded;
      },
    });
    await controller.loadProject();
    eq(
      toasts,
      [
        {
          message: "Load project failed: corrupt project file",
          severity: "error",
        },
      ],
      "load: real failure toasts the typed message, never the wire JSON",
    );
    check(
      loadErrorMessage(coded) === "corrupt project file",
      "loadErrorMessage unwraps the typed wire shape",
    );
    check(
      loadErrorMessage("plain") === "plain",
      "loadErrorMessage keeps legacy text verbatim",
    );
  }

  // ── sample: mount failure never loads ──────────────────────────
  {
    const { controller, events, toasts } = makeController({
      mountSample: async () => ({
        ok: false,
        errors: ["texture missing", "audio missing"],
      }),
    });
    await controller.openSampleNow("platformer-minimal");
    eq(events, [], "sample: mount failure loads nothing");
    eq(
      toasts,
      [
        {
          message: "Open example failed: texture missing; audio missing",
          severity: "error",
        },
      ],
      "sample: mount failure joins every error",
    );
  }

  // ── sample: success loads and toasts the label ─────────────────
  {
    const mounted: string[] = [];
    const { controller, events, toasts } = makeController({
      mountSample: async (id) => {
        mounted.push(id);
        return { ok: true, errors: [] };
      },
    });
    await controller.openSampleNow("demo-plataformas");
    eq(mounted, ["demo-plataformas"], "sample: mounts the requested example");
    eq(
      events,
      [
        "loadProject",
        "refreshScenes",
        "refreshScene",
        "bumpGeneration",
        "clearSelection",
      ],
      "sample: mounts, loads, re-observes, bumps generation",
    );
    eq(
      toasts,
      [{ message: "Opened Platformer Minimal example", severity: "success" }],
      "sample: success toast names the example label",
    );
  }

  // ── sample: load failure surfaces typed cause ──────────────────
  {
    const { controller, toasts } = makeController({
      loadProject: async () => {
        throw JSON.stringify({
          code: "store_error",
          message: "opfs unavailable",
        });
      },
    });
    await controller.openSampleNow("platformer-minimal");
    eq(
      toasts,
      [{ message: "Open example failed: opfs unavailable", severity: "error" }],
      "sample: load failure toasts the typed cause",
    );
  }

  // ── restore: happy path leaves replaced documents ──────────────
  {
    const backup = {
      manifest: {
        format: "bevy2d-project-backup",
        version: 1,
        codeDraft: { path: "sources/main.rs" },
        files: [],
        excluded: [],
      },
      files: new Map([["project.json", new Uint8Array([1])]]),
    } as unknown as ValidatedBackup;
    const { controller, events, toasts } = makeController({
      getEditorMode: () => "asset-authoring",
      restoreBackupToOpfs: async () => {
        events.push("restoreWrite");
        return { written: 5, deleted: 2 };
      },
    });
    await controller.restoreBackupNow(backup);
    eq(
      events,
      [
        "quota:4242",
        "restoreWrite",
        "rehydrate",
        "loadProject",
        "refreshScenes",
        "refreshScene",
        "bumpGeneration",
        "clearSelection",
        "closeAsset",
        "clearAssetPath",
        "mode:scene",
      ],
      "restore: quota → write → rehydrate → reload → leave replaced documents",
    );
    eq(
      toasts,
      [
        {
          message:
            "Imported project backup: 5 file(s) restored, including the code draft for sources/main.rs; removed 2 stale destination file(s)",
          severity: "success",
        },
      ],
      "restore: success toast carries draft and stale-file notes",
    );
  }

  // ── restore: already in scene mode, no draft/stale notes ───────
  {
    const backup = {
      manifest: {
        format: "bevy2d-project-backup",
        version: 1,
        codeDraft: null,
        files: [],
        excluded: [],
      },
      files: new Map<string, Uint8Array>(),
    } as unknown as ValidatedBackup;
    const { controller, events, toasts } = makeController({
      restoreBackupToOpfs: async () => ({ written: 2, deleted: 0 }),
    });
    await controller.restoreBackupNow(backup);
    check(
      !events.includes("closeAsset"),
      "restore: scene mode keeps the asset document closed already",
    );
    check(!events.includes("mode:scene"), "restore: scene mode is not re-set");
    eq(
      toasts,
      [
        {
          message: "Imported project backup: 2 file(s) restored",
          severity: "success",
        },
      ],
      "restore: plain success toast without notes",
    );
  }

  // ── restore: failure toasts the typed cause ────────────────────
  {
    const backup = {
      manifest: { codeDraft: null },
      files: new Map<string, Uint8Array>(),
    } as unknown as ValidatedBackup;
    const { controller, events, toasts } = makeController({
      ensureStorageQuota: async () => {
        throw JSON.stringify({
          code: "store_error",
          message: "quota exceeded",
        });
      },
    });
    await controller.restoreBackupNow(backup);
    eq(events, [], "restore: quota failure writes nothing");
    eq(
      toasts,
      [
        {
          message: "Import project backup failed: quota exceeded",
          severity: "error",
        },
      ],
      "restore: failure toasts the typed cause",
    );
  }

  console.log(
    `document-lifecycle-controller proof: ${assertions} assertions PASS`,
  );
}

void main();
