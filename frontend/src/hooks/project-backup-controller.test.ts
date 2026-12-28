/**
 * Headless node proof for the project backup control
 * (TASK-733, R26 b15; originally TASK-523). Bundled and run by
 * the shared TASK-403 Node runner, same harness as
 * `build-export-dialog-controller.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is a React hook and this repo
 * has no hook-rendering harness. The export/import chain used to
 * be inlined in that hook; it now lives in
 * `ProjectBackupController` — the exact object the hook wires —
 * so the guard chain order, the editor-UI destination filter and
 * the claim-once replacement confirmation are proven here against
 * deferred fakes. The terminal write+reload stays in
 * `DocumentLifecycleController` (injected as `restoreNow`).
 *
 * Scenarios:
 * - export: dirty code draft folded, dirty scene named excluded
 *   (warning); editor-UI exclusions never downgrade; failure toast
 * - file selected: open guard → cancelled, nothing validated;
 *   invalid bytes → failed, nothing imported
 * - guard chain order: scene dirty → scene-guard intent with the
 *   backup payload; code dirty → code leave guard; asset dirty →
 *   asset leave guard; `skip*Check` bypasses its own guard only
 * - destination: only dock-prefs → restore directly; a project
 *   file → confirmation published, confirm restores exactly once
 *   (double confirm is a no-op), cancel drops the payload;
 *   listing failure → error toast, nothing restored
 */

import type {
  ExportBackupResult,
  ValidatedBackup,
} from "../services/project-backup";
import {
  ProjectBackupController,
  type BackupFileLike,
  type ProjectBackupDeps,
} from "./project-backup-controller";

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

function makeBackup(
  overrides: {
    files?: number;
    codeDraftPath?: string | null;
  } = {},
): ValidatedBackup {
  const files = new Map<string, Uint8Array>();
  for (let i = 0; i < (overrides.files ?? 2); i += 1) {
    files.set(`file-${i}.json`, new Uint8Array([i]));
  }
  return {
    manifest: {
      format: "bevy2d-project-backup",
      version: 1,
      codeDraft:
        overrides.codeDraftPath === undefined
          ? null
          : { path: overrides.codeDraftPath },
      files: [],
      excluded: [],
    },
    files,
  } as unknown as ValidatedBackup;
}

interface Harness {
  controller: ProjectBackupController;
  events: string[];
  toasts: Toast[];
  sceneGuardOffers: unknown[];
  documentGuardOffers: Array<{ channel: string; target: unknown }>;
  restored: ValidatedBackup[];
  seq: { value: number };
}

function makeController(
  tweak: Partial<ProjectBackupDeps> = {},
  scenesOverride: Partial<
    ProjectBackupDeps["getScenesSnapshot"] extends () => infer R ? R : never
  > = {},
): Harness {
  const events: string[] = [];
  const toasts: Toast[] = [];
  const sceneGuardOffers: unknown[] = [];
  const documentGuardOffers: Harness["documentGuardOffers"] = [];
  const restored: ValidatedBackup[] = [];
  const seq = { value: 100 };
  const deps: ProjectBackupDeps = {
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    isGuardDialogOpen: () => false,
    getScenesSnapshot: () => ({
      scenes: [{ id: "Alpha", name: "Alpha" }],
      currentId: "Alpha",
      currentDirty: false,
      ...scenesOverride,
    }),
    getEditorMode: () => "scene",
    isCodeDirty: () => false,
    isAssetDirty: () => false,
    getCodeDraft: () => null,
    nextSceneGuardSeq: () => ++seq.value,
    offerSceneGuard: (intent) => {
      sceneGuardOffers.push(intent);
      events.push("sceneGuard");
    },
    offerDocumentGuard: (channel, target) => {
      documentGuardOffers.push({ channel, target });
      events.push(`docGuard:${channel}`);
    },
    listProjectFiles: async () => [],
    exportToBrowser: async (): Promise<ExportBackupResult> => ({
      fileCount: 4,
      zipBytes: 900,
      excluded: [],
      codeDraftPath: null,
    }),
    validateBackup: async () => makeBackup(),
    restoreNow: async (backup) => {
      restored.push(backup);
      events.push("restore");
    },
    ...tweak,
  };
  return {
    controller: new ProjectBackupController(deps),
    events,
    toasts,
    sceneGuardOffers,
    documentGuardOffers,
    restored,
    seq,
  };
}

function fileLike(bytes: number[] = [1, 2, 3]): BackupFileLike {
  return {
    arrayBuffer: async () => new Uint8Array(bytes).buffer as ArrayBuffer,
  };
}

async function main(): Promise<void> {
  // ── export: clean success ──────────────────────────────────────
  {
    const { controller, toasts } = makeController();
    await controller.exportBackup();
    check(
      toasts.length === 1 && toasts[0].severity === "success",
      "export: clean export toasts success",
    );
    check(
      toasts[0].message.startsWith(
        "Exported project backup (4 file(s)). Keep the zip outside the browser",
      ),
      "export: success wording keeps the OPFS-origin warning",
    );
  }

  // ── export: dirty draft + dirty scene ──────────────────────────
  {
    let seenDraftName: string | null | undefined;
    let seenDirtyScene: string | null | undefined;
    const { controller, toasts } = makeController(
      {
        getCodeDraft: () => ({
          opfsPath: "sources/main.rs",
          content: "draft",
          dirty: true,
        }),
        exportToBrowser: async (opts) => {
          seenDraftName = opts.codeDraft?.opfsPath ?? null;
          seenDirtyScene = opts.dirtySceneName;
          return {
            fileCount: 6,
            zipBytes: 10,
            excluded: [
              { reason: "unsaved scene edits" },
              { path: "dock-prefs.json", reason: "editor ui state" },
            ],
            codeDraftPath: "sources/main.rs",
          };
        },
      },
      { currentDirty: true },
    );
    await controller.exportBackup();
    check(
      seenDraftName === "sources/main.rs",
      "export: dirty code draft is folded in",
    );
    check(
      seenDirtyScene === "Alpha",
      "export: dirty scene is named as excluded",
    );
    check(
      toasts[0].severity === "warning",
      "export: notable exclusions downgrade to warning",
    );
    check(
      toasts[0].message.includes(
        "including your unsaved code draft (sources/main.rs)",
      ),
      "export: toast names the folded draft",
    );
    check(
      toasts[0].message.includes("Excluded: unsaved scene edits."),
      "export: editor-ui exclusion is not listed as notable",
    );
  }

  // ── export: only editor-ui exclusions stay success ─────────────
  {
    const { controller, toasts } = makeController({
      exportToBrowser: async () => ({
        fileCount: 1,
        zipBytes: 1,
        excluded: [{ path: "dock-prefs.json", reason: "editor ui state" }],
        codeDraftPath: null,
      }),
    });
    await controller.exportBackup();
    check(
      toasts[0].severity === "success",
      "export: dock-prefs exclusion alone keeps success",
    );
    check(
      !toasts[0].message.includes("Excluded:"),
      "export: dock-prefs exclusion is silent",
    );
  }

  // ── export: failure ────────────────────────────────────────────
  {
    const { controller, toasts } = makeController({
      exportToBrowser: async () => {
        throw new Error("opfs gone");
      },
    });
    await controller.exportBackup();
    eq(
      toasts,
      [
        {
          message: "Export project backup failed: Error: opfs gone",
          severity: "error",
        },
      ],
      "export: failure keeps the legacy error toast",
    );
  }

  // ── file selected: guard already open ──────────────────────────
  {
    let validated = false;
    const { controller, toasts, restored } = makeController({
      isGuardDialogOpen: () => true,
      validateBackup: async () => {
        validated = true;
        return makeBackup();
      },
    });
    await controller.handleFileSelected(fileLike());
    check(!validated, "import: open guard cancels before validation");
    eq(restored, [], "import: open guard restores nothing");
    check(
      toasts[0].message.startsWith(
        "Import project backup cancelled: finish the open unsaved-changes decision first.",
      ),
      "import: open guard explains the cancellation",
    );
  }

  // ── file selected: invalid bytes write nothing ─────────────────
  {
    const { controller, toasts, restored } = makeController({
      validateBackup: async () => {
        throw new Error("bad zip");
      },
    });
    await controller.handleFileSelected(fileLike());
    eq(restored, [], "import: invalid backup restores nothing");
    check(
      toasts[0].message ===
        "Import project backup failed: Error: bad zip Nothing was imported.",
      "import: invalid backup keeps the nothing-imported wording",
    );
    check(
      controller.getSnapshot() === null,
      "import: invalid backup opens no confirmation",
    );
  }

  // ── guard chain: dirty scene defers whole ──────────────────────
  {
    const backup = makeBackup();
    const { controller, sceneGuardOffers, documentGuardOffers, restored, seq } =
      makeController({}, { currentDirty: true });
    await controller.continueAfterGuards({ backup });
    eq(restored, [], "chain: dirty scene restores nothing yet");
    eq(documentGuardOffers, [], "chain: dirty scene stops at the scene guard");
    check(
      sceneGuardOffers.length === 1,
      "chain: exactly one scene-guard intent offered",
    );
    const intent = sceneGuardOffers[0] as {
      intentId: number;
      kind: string;
      backup: ValidatedBackup;
      sourceName: string;
    };
    check(
      intent.kind === "import-backup",
      "chain: intent kind is import-backup",
    );
    check(
      intent.backup === backup,
      "chain: intent carries the validated backup by reference",
    );
    check(intent.sourceName === "Alpha", "chain: intent names the dirty scene");
    check(
      intent.intentId === seq.value && seq.value === 101,
      "chain: intent generation comes from the hook seq",
    );
  }

  // ── guard chain: skipSceneCheck falls through to code guard ────
  {
    const backup = makeBackup();
    const { controller, documentGuardOffers } = makeController(
      { getEditorMode: () => "code", isCodeDirty: () => true },
      { currentDirty: true },
    );
    await controller.continueAfterGuards({ backup, skipSceneCheck: true });
    eq(
      documentGuardOffers.map((o) => o.channel),
      ["code"],
      "chain: scene skip falls through to the code leave guard",
    );
    const target = documentGuardOffers[0].target as {
      type: string;
      backup: ValidatedBackup;
    };
    check(
      target.type === "import-backup" && target.backup === backup,
      "chain: code guard carries the backup target",
    );
  }

  // ── guard chain: asset guard after code passes ─────────────────
  {
    const backup = makeBackup();
    const { controller, documentGuardOffers } = makeController({
      getEditorMode: () => "asset-authoring",
      isAssetDirty: () => true,
    });
    await controller.continueAfterGuards({ backup });
    eq(
      documentGuardOffers.map((o) => o.channel),
      ["asset"],
      "chain: dirty asset document defers behind the asset guard",
    );
  }

  // ── destination: only editor prefs → restore directly ──────────
  {
    const backup = makeBackup();
    const { controller, restored } = makeController({
      listProjectFiles: async () => ["dock-prefs.json"],
    });
    await controller.continueAfterGuards({ backup });
    eq(
      restored,
      [backup],
      "destination: prefs-only origin restores without confirmation",
    );
    check(
      controller.getSnapshot() === null,
      "destination: no confirmation published",
    );
  }

  // ── destination: project present → confirmation, claim once ────
  {
    const backup = makeBackup({ files: 3, codeDraftPath: "sources/main.rs" });
    const { controller, restored, events } = makeController({
      listProjectFiles: async () => ["dock-prefs.json", "project.json"],
    });
    await controller.continueAfterGuards({ backup });
    eq(restored, [], "confirmation: nothing restored before confirm");
    const message = controller.getSnapshot();
    check(
      message !== null &&
        message.startsWith(
          "Replace the project stored in this browser with the backup (3 file(s), including the code draft for sources/main.rs)?",
        ),
      "confirmation: message names count and folded draft",
    );
    await controller.confirm();
    eq(restored, [backup], "confirmation: confirm restores the claimed backup");
    check(
      controller.getSnapshot() === null,
      "confirmation: confirm closes the message",
    );
    await controller.confirm();
    eq(restored, [backup], "confirmation: double confirm cannot restore twice");
    eq(
      events.filter((e) => e === "restore"),
      ["restore"],
      "confirmation: exactly one restore ran",
    );
  }

  // ── confirmation: cancel drops the payload ─────────────────────
  {
    const backup = makeBackup({ files: 1 });
    const { controller, restored } = makeController({
      listProjectFiles: async () => ["project.json"],
    });
    await controller.continueAfterGuards({ backup });
    controller.cancel();
    check(controller.getSnapshot() === null, "cancel: message cleared");
    await controller.confirm();
    eq(
      restored,
      [],
      "cancel: a later confirm restores nothing (payload dropped)",
    );
  }

  // ── destination listing failure ────────────────────────────────
  {
    const { controller, toasts, restored } = makeController({
      listProjectFiles: async () => {
        throw new Error("opfs listing failed");
      },
    });
    await controller.continueAfterGuards({ backup: makeBackup() });
    eq(restored, [], "destination failure: nothing restored");
    eq(
      toasts,
      [
        {
          message: "Import project backup failed: Error: opfs listing failed",
          severity: "error",
        },
      ],
      "destination failure: error toast keeps the cause",
    );
  }

  console.log(`project-backup-controller proof: ${assertions} assertions PASS`);
}

void main();
