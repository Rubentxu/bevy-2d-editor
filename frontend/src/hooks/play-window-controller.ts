/**
 * Native-window handoff dialog control extracted from
 * `useSceneHandlers` (TASK-733, R26 b15; originally TASK-581).
 *
 * The installed Studio exposes no host channel (serve-bundle is
 * static-only), so confirming builds a downloadable package of
 * one precise revision and shows the `play-window` command —
 * nothing is launched, connected or executed from the page.
 * Snapshot reads the current document (`get_scene_snapshot`,
 * read-only precedent in useScenes) and overlays it inside the
 * package only: OPFS, the dirty flag and undo history are never
 * touched. Save-first reuses the receipt-confirmed save
 * (`DocumentLifecycleController.saveSceneByName`); for an
 * unregistered scene it defers through the naming modal (the
 * TASK-720 after-save intent), exactly like the backup import.
 *
 * Dialog state and the flight token live here whole (the
 * `BuildExportDialogController` wiring pattern); the hook only
 * subscribes via `useSyncExternalStore` and supplies the
 * after-save gate operations as deps. `invalidateFlight()` is
 * what the naming-modal Cancel calls when it drops a deferred
 * `play-window` intent: a build already in flight can no longer
 * publish, and the draft stays exactly as edited.
 *
 * Proven headless by `play-window-controller.test.ts` against
 * deferred fakes — the exact object the hook wires.
 */
import {
  PlayWindowHandoffError,
  playWindowResultInfo,
} from "../services/play-window-handoff";
import type {
  BuildPlayWindowPackageOptions,
  PlayWindowDialogState,
  PlayWindowDirtyChoice,
  PlayWindowHandoffMode,
  PlayWindowPackage,
  PlayWindowRevisionKind,
} from "../services/play-window-handoff";
import type { CodeDraftForBackup } from "../services/project-backup";
import type { ToastSeverity } from "./useToasts";

export interface PlayWindowScenesSnapshot {
  scenes: ReadonlyArray<{
    id: string;
    name: string;
    provisional?: boolean;
    nameAnchored?: boolean;
  }>;
  currentId: string | null;
}

export interface PlayWindowDeps {
  addToast: (message: string, severity?: ToastSeverity) => unknown;
  /** True while the integrated preview runs (open is refused). */
  isPlayModeActive: () => boolean;
  /** Raw bridge `get_scene_snapshot` result (stringified here). */
  getSceneSnapshotRaw: () => unknown;
  getCodeDraft: () => CodeDraftForBackup | null;
  getScenesSnapshot: () => PlayWindowScenesSnapshot;
  buildPackage: (
    options: BuildPlayWindowPackageOptions,
  ) => Promise<PlayWindowPackage>;
  downloadPackage: (pkg: PlayWindowPackage) => void;
  /** Receipt-confirmed scene save (lifecycle controller). */
  saveSceneByName: (name: string) => Promise<boolean>;
  /** Offer the deferred after-save `play-window` intent (hook gate). */
  offerAfterSavePlayWindow: (mode: PlayWindowHandoffMode) => void;
  /** Cancel the after-save intent when it is a `play-window` one. */
  cancelAfterSavePlayWindow: () => void;
  /** Open the first-save naming modal. */
  openSaveModal: () => void;
}

export interface PlayWindowConfirmArgs {
  mode: PlayWindowHandoffMode;
  choice: PlayWindowDirtyChoice | "saved";
}

export class PlayWindowController {
  private state: PlayWindowDialogState = { kind: "closed" };
  private readonly listeners = new Set<() => void>();
  private readonly deps: PlayWindowDeps;
  private token = 0;

  constructor(deps: PlayWindowDeps) {
    this.deps = deps;
  }

  getSnapshot = (): PlayWindowDialogState => this.state;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private publish(next: PlayWindowDialogState): void {
    this.state = next;
    for (const listener of this.listeners) listener();
  }

  /** Open the dialog; refused with a cause while preview runs. */
  open = (mode: PlayWindowHandoffMode): void => {
    if (this.deps.isPlayModeActive()) {
      this.deps.addToast(
        "Stop the integrated preview first — the native-window package is prepared from the editing document, not the running preview.",
        "warning",
      );
      return;
    }
    this.publish({ kind: "choose", mode });
  };

  /**
   * Build the package for one precise revision. A settle landing
   * after the flight was invalidated (cancel / newer confirm)
   * publishes nothing: no download, no toast, no state change.
   */
  private build = async (args: {
    mode: PlayWindowHandoffMode;
    revision: PlayWindowRevisionKind;
    token: number;
  }): Promise<void> => {
    const { buildPackage, downloadPackage, addToast } = this.deps;
    const stale = () => args.token !== this.token;
    try {
      let snapshotSceneJson: string | null = null;
      if (args.revision === "snapshot") {
        const raw = this.deps.getSceneSnapshotRaw();
        snapshotSceneJson =
          typeof raw === "string"
            ? raw
            : raw === null || raw === undefined
              ? null
              : JSON.stringify(raw);
        if (!snapshotSceneJson) {
          throw new PlayWindowHandoffError(
            "No current scene document is available for a temporary snapshot — open a scene, or save first and package the saved revision.",
          );
        }
      }
      const draft = this.deps.getCodeDraft();
      const snapshot = this.deps.getScenesSnapshot();
      const current = snapshot.scenes.find((s) => s.id === snapshot.currentId);
      const pkg = await buildPackage({
        mode: args.mode,
        revision: args.revision,
        snapshotSceneJson,
        currentSceneId: snapshot.currentId,
        currentSceneName: current?.name ?? null,
        codeDraft: draft
          ? {
              opfsPath: draft.opfsPath,
              content: draft.content,
              dirty: draft.dirty,
            }
          : null,
      });
      if (stale()) return;
      downloadPackage(pkg);
      this.publish({
        kind: "done",
        result: playWindowResultInfo(pkg),
      });
      addToast(
        `Native-window package downloaded (${pkg.fileCount} file(s), ${pkg.manifest.revision} revision, target ${pkg.scenePath}) — run the play-window command to open it. Nothing was launched.`,
        "success",
      );
    } catch (e) {
      if (stale()) return;
      this.publish({
        kind: "error",
        mode: args.mode,
        message: e instanceof Error ? e.message : String(e),
      });
      addToast(`Play in native window failed: ${e}`, "error");
    }
  };

  /**
   * The naming-modal save just confirmed (TASK-720 after-save
   * route): build from the saved revision under the current
   * flight token, so a Cancel that landed first (token bumped)
   * still suppresses the build.
   */
  buildAfterSave = async (mode: PlayWindowHandoffMode): Promise<void> => {
    await this.build({
      mode,
      revision: "saved-after-save",
      token: this.token,
    });
  };

  /**
   * Naming-modal Cancel with a deferred `play-window` intent:
   * invalidate the flight so no package can land behind the
   * cancelled save (the draft stays exactly as edited).
   */
  invalidateFlight = (): void => {
    this.token += 1;
  };

  confirm = async (args: PlayWindowConfirmArgs): Promise<void> => {
    const token = ++this.token;
    if (args.choice === "save-first") {
      const snapshot = this.deps.getScenesSnapshot();
      const byId = snapshot.scenes.find((s) => s.id === snapshot.currentId);
      if (byId && !byId.provisional && !byId.nameAnchored) {
        this.publish({ kind: "working", mode: args.mode });
        const saved = await this.deps.saveSceneByName(byId.name);
        if (token !== this.token) return;
        if (!saved) {
          this.publish({
            kind: "error",
            mode: args.mode,
            message:
              "The save did not confirm, so no package was built — your edits are preserved exactly as they were. Retry, or use a temporary snapshot instead.",
          });
          return;
        }
        await this.build({
          mode: args.mode,
          revision: "saved-after-save",
          token,
        });
        return;
      }
      // No registered identity to save under: the existing
      // naming modal runs first (Cancel there cancels the
      // package too); its confirmed save continues via
      // `buildAfterSave` from the hook's after-save resolution.
      this.deps.offerAfterSavePlayWindow(args.mode);
      this.publish({ kind: "closed" });
      this.deps.openSaveModal();
      return;
    }
    this.publish({ kind: "working", mode: args.mode });
    await this.build({
      mode: args.mode,
      revision: args.choice === "snapshot" ? "snapshot" : "saved",
      token,
    });
  };

  /** Close with zero effects; a deferred package dies with it. */
  cancel = (): void => {
    this.token += 1;
    this.deps.cancelAfterSavePlayWindow();
    this.publish({ kind: "closed" });
  };

  /** Error → back to the choice screen, same mode. */
  back = (): void => {
    if (this.state.kind === "error") {
      this.publish({ kind: "choose", mode: this.state.mode });
    }
  };
}
