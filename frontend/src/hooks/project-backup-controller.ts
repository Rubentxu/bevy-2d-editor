/**
 * Project backup export/import control extracted from
 * `useSceneHandlers` (TASK-733, R26 b15; originally TASK-523).
 *
 * Export reads OPFS directly (the persisted project) and folds a
 * dirty code draft over its persisted source; unsaved *scene*
 * edits exist only in the session, so they are named as excluded
 * (toast + manifest) instead of silently dropped. Import
 * validates the whole set first, then resolves dirty destination
 * work through the existing guards in chain order — scene dialog
 * (TASK-538 route), code/asset leave guards (`import-backup`
 * DocumentTarget) — then an explicit replacement confirmation
 * when the destination already holds a project, and only then
 * writes. The terminal write+reload is
 * `DocumentLifecycleController.restoreBackupNow`, injected here
 * as `restoreNow`.
 *
 * The replacement-confirmation payload is claimed — and cleared —
 * synchronously by Confirm/Cancel (TASK-720), so a double-click
 * cannot restore twice and a cancelled confirmation drops its
 * bytes with the same settle. The confirmation message is owned
 * here and published via subscribe/getSnapshot (the
 * `BuildExportDialogController` wiring pattern); the hook only
 * subscribes.
 *
 * The `skip*Check` options mark the guard this chain already
 * resolved: render closures captured before a save flight would
 * otherwise re-report that same document dirty and loop the
 * dialog. Guard offers still ride the hook's single TASK-720
 * gates; generation (`nextSceneGuardSeq`) is supplied by the
 * hook so ids stay unique per gate.
 *
 * Proven headless by `project-backup-controller.test.ts` against
 * deferred fakes — the exact object the hook wires.
 */
import { isEditorUiOpfsFile } from "../services/project-backup";
import type {
  CodeDraftForBackup,
  ExportBackupResult,
  ValidatedBackup,
} from "../services/project-backup";
import {
  importBackupIntent,
  type DocumentGuardChannel,
  type SceneGuardIntent,
} from "./scene-navigation-intent";
import type { DocumentTarget } from "./useEditorWorkspaceController";
import type { ToastSeverity } from "./useToasts";

export interface ProjectBackupScenesSnapshot {
  scenes: ReadonlyArray<{ id: string; name: string }>;
  currentId: string | null;
  currentDirty: boolean;
}

/** Minimal structural file surface (a real `File` satisfies it). */
export interface BackupFileLike {
  arrayBuffer: () => Promise<ArrayBuffer>;
}

export interface ProjectBackupDeps {
  addToast: (message: string, severity?: ToastSeverity) => unknown;
  /** True while any unsaved-changes guard dialog is open. */
  isGuardDialogOpen: () => boolean;
  getScenesSnapshot: () => ProjectBackupScenesSnapshot;
  getEditorMode: () => string;
  isCodeDirty: () => boolean;
  isAssetDirty: () => boolean;
  getCodeDraft: () => CodeDraftForBackup | null;
  /** Next generation for the scene-guard gate (hook-owned seq). */
  nextSceneGuardSeq: () => number;
  offerSceneGuard: (intent: SceneGuardIntent) => void;
  offerDocumentGuard: (
    channel: DocumentGuardChannel,
    target: DocumentTarget | null,
  ) => void;
  /** Raw OPFS project file list (unfiltered; prefs filtered here). */
  listProjectFiles: () => Promise<string[]>;
  exportToBrowser: (options: {
    codeDraft: CodeDraftForBackup | null;
    dirtySceneName: string | null;
  }) => Promise<ExportBackupResult>;
  validateBackup: (bytes: Uint8Array) => Promise<ValidatedBackup>;
  /** Terminal write+reload (`DocumentLifecycleController`). */
  restoreNow: (validated: ValidatedBackup) => Promise<void>;
}

export interface ContinueImportOptions {
  backup: ValidatedBackup;
  skipSceneCheck?: boolean;
  skipCodeCheck?: boolean;
  skipAssetCheck?: boolean;
}

export class ProjectBackupController {
  private confirmMessage: string | null = null;
  private pendingRestore: ValidatedBackup | null = null;
  private readonly listeners = new Set<() => void>();
  private readonly deps: ProjectBackupDeps;

  constructor(deps: ProjectBackupDeps) {
    this.deps = deps;
  }

  getSnapshot = (): string | null => this.confirmMessage;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private publish(message: string | null): void {
    this.confirmMessage = message;
    for (const listener of this.listeners) listener();
  }

  /** Claim-and-clear the pending restore payload (at most once). */
  private claimPendingRestore(): ValidatedBackup | null {
    const backup = this.pendingRestore;
    this.pendingRestore = null;
    return backup;
  }

  /**
   * Export the OPFS project as a portable backup zip (download).
   * docks-prefs.json is routine (editor UI state, recorded in the
   * manifest) — only notable exclusions (unsaved scene edits,
   * .tmp shadows) downgrade the toast to a warning.
   */
  exportBackup = async (): Promise<void> => {
    const { getCodeDraft, getScenesSnapshot, exportToBrowser, addToast } =
      this.deps;
    try {
      const draft = getCodeDraft();
      const snapshot = getScenesSnapshot();
      const current = snapshot.scenes.find((s) => s.id === snapshot.currentId);
      const result = await exportToBrowser({
        codeDraft: draft
          ? {
              opfsPath: draft.opfsPath,
              content: draft.content,
              dirty: draft.dirty,
            }
          : null,
        dirtySceneName: snapshot.currentDirty
          ? (current?.name ?? snapshot.currentId ?? "current scene")
          : null,
      });
      const draftNote = result.codeDraftPath
        ? `, including your unsaved code draft (${result.codeDraftPath})`
        : "";
      const notableExcluded = result.excluded.filter(
        (e) => !(e.path && isEditorUiOpfsFile(e.path)),
      );
      const excludedNote =
        notableExcluded.length > 0
          ? ` Excluded: ${notableExcluded
              .map((e) => e.path ?? e.reason)
              .join(
                "; ",
              )}. Save the scene (Ctrl+S) and export again to include it.`
          : "";
      addToast(
        `Exported project backup (${result.fileCount} file(s)${draftNote}).${excludedNote} ` +
          `Keep the zip outside the browser — the project lives in this origin's OPFS and does not follow you to another origin, profile or browser.`,
        notableExcluded.length > 0 ? "warning" : "success",
      );
    } catch (e) {
      addToast(`Export project backup failed: ${e}`, "error");
    }
  };

  /**
   * Resolve dirty destination work in chain order, then either
   * ask for replacement confirmation (destination already holds a
   * project) or restore directly (empty destination).
   */
  continueAfterGuards = async (opts: ContinueImportOptions): Promise<void> => {
    const {
      getScenesSnapshot,
      getEditorMode,
      isCodeDirty,
      isAssetDirty,
      nextSceneGuardSeq,
      offerSceneGuard,
      offerDocumentGuard,
      listProjectFiles,
      restoreNow,
      addToast,
    } = this.deps;
    const backup = opts.backup;
    const snapshot = getScenesSnapshot();
    if (!opts.skipSceneCheck && snapshot.currentDirty) {
      const current = snapshot.scenes.find((s) => s.id === snapshot.currentId);
      offerSceneGuard(
        importBackupIntent(
          nextSceneGuardSeq(),
          backup,
          current?.name ?? snapshot.currentId ?? "Current scene",
        ),
      );
      return;
    }
    if (!opts.skipCodeCheck && getEditorMode() === "code" && isCodeDirty()) {
      offerDocumentGuard("code", { type: "import-backup", backup });
      return;
    }
    if (
      !opts.skipAssetCheck &&
      getEditorMode() === "asset-authoring" &&
      isAssetDirty()
    ) {
      offerDocumentGuard("asset", { type: "import-backup", backup });
      return;
    }
    let destinationFiles: string[];
    try {
      // dock-prefs.json is editor UI state, not a project: a
      // destination holding only prefs is still an empty origin
      // (no replacement confirmation, nothing project-like lost).
      destinationFiles = (await listProjectFiles()).filter(
        (p) => !isEditorUiOpfsFile(p),
      );
    } catch (e) {
      addToast(`Import project backup failed: ${e}`, "error");
      return;
    }
    if (destinationFiles.length > 0) {
      const count = backup.files.size;
      const draft = backup.manifest.codeDraft;
      this.pendingRestore = backup;
      this.publish(
        `Replace the project stored in this browser with the backup ` +
          `(${count} file(s)${draft ? `, including the code draft for ${draft.path}` : ""})? ` +
          `The current project's files will be removed. Export a backup of it first if you may need it back.`,
      );
      return;
    }
    await restoreNow(backup);
  };

  /**
   * A backup zip chosen in the persistent hidden file input.
   * Validates the whole set before anything is written; invalid
   * imports write nothing.
   */
  handleFileSelected = async (file: BackupFileLike): Promise<void> => {
    const { isGuardDialogOpen, validateBackup, addToast } = this.deps;
    if (isGuardDialogOpen()) {
      addToast(
        "Import project backup cancelled: finish the open unsaved-changes decision first. Nothing was imported.",
        "error",
      );
      return;
    }
    let backup: ValidatedBackup;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      backup = await validateBackup(bytes);
    } catch (e) {
      addToast(
        `Import project backup failed: ${e} Nothing was imported.`,
        "error",
      );
      return;
    }
    await this.continueAfterGuards({ backup });
  };

  /** Replacement confirmation: claim the payload once and restore. */
  confirm = async (): Promise<void> => {
    this.publish(null);
    const backup = this.claimPendingRestore();
    if (backup) await this.deps.restoreNow(backup);
  };

  /** Replacement cancel: drop the payload with the same settle. */
  cancel = (): void => {
    this.publish(null);
    this.claimPendingRestore();
  };
}
