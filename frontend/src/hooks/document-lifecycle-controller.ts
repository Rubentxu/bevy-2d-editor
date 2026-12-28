/**
 * Document lifecycle workflows extracted from `useSceneHandlers`
 * (TASK-733, R26 b15).
 *
 * The root hook used to inline the receipt-confirmed scene save,
 * the `load_project` reload, the sample open and the backup
 * restore sequence between the editor-mode guards and the entity
 * handlers. Those workflows now live here whole — each with small
 * inputs/outputs over injected deps — and the hook only composes
 * them (selection-intent capture, document generation, dialog
 * flags and workspace setters stay in the hook and reach this
 * controller as deps). No universal controller: errors, toasts and
 * refusals keep their exact pre-extraction wording and semantics,
 * including the TASK-504 receipt confirmation and the TASK-512
 * reload generation guard.
 *
 * `openSampleNow`/`loadProject` here are the RAW continuations
 * (mount + load + refresh), mirroring the pre-extraction split:
 * the dirty guards that defer behind them (TASK-538 scene guard,
 * TASK-542 no-saved-project dialog) stay in the hook, which calls
 * these only when the target may land.
 *
 * Headless by design (same harness as
 * `build-export-dialog-controller.test.ts`): every seam is an
 * injected dep, so `document-lifecycle-controller.test.ts` proves
 * the exact object the hook wires against deferred fakes.
 */
import { parseTypedWasmError } from "../services/typed-wasm-error";
import { confirmSaveReceipt } from "./scene-list-reconciliation";
import type { SaveSceneReceiptLike } from "./scene-list-reconciliation";
import type { SceneListObservation } from "./useScenes";
import type { SelectionIntentSnapshot } from "./scene-state-controller";
import type { EditorMode } from "../components/MenuBar";
import type { ValidatedBackup } from "../services/project-backup";
import type { SampleId } from "../services/sampleLoader";
import type { ToastSeverity } from "./useToasts";

/**
 * TASK-542/TASK-709: the Rust `load_project` binding signals the
 * expected first-run state ("nothing saved yet") with the stable
 * `ErrorCode::NoSavedProject` wire code (`no_saved_project`) in its
 * typed `{code, message}` throw — its `js_exists(PROJECT_FILE)`
 * guard in editor-bevy — while real load failures carry distinct
 * codes (corrupt file `invalid_format`, unreadable store
 * `store_error`, unsupported version `unsupported_version`).
 * Branching on the code is what lets `loadProject` show the empty
 * state instead of a raw error toast, without a `project_exists`
 * pre-check that would skip the load attempt other surfaces (and
 * their bridge spies) rely on. The historical message text stays
 * verbatim for legacy surfaces that still read it.
 *
 * Moved here verbatim from `useSceneHandlers` (TASK-733); the hook
 * re-exports these names so existing importers are untouched.
 */
export const NO_SAVED_PROJECT_ERROR = "project.json not found";

/** Stable Rust `ErrorCode` wire string for the no-saved-project absence. */
export const NO_SAVED_PROJECT_CODE = "no_saved_project";

export function isNoSavedProjectError(e: unknown): boolean {
  const typed = parseTypedWasmError(String(e));
  // An explicit code is authoritative in both directions
  // (TASK-459 pattern): a coded failure is the absence only when
  // its code says so, whatever its message text. The bare legacy
  // string matches only when no code rode along (TASK-709 AC2).
  if (typed.code !== null) return typed.code === NO_SAVED_PROJECT_CODE;
  return typed.message.trim() === NO_SAVED_PROJECT_ERROR;
}

/**
 * Human text of a bridge failure: the typed message when the Rust
 * throw carried one, else the raw legacy text — so toasts never
 * leak the `{code, message}` JSON wire shape.
 */
export function loadErrorMessage(e: unknown): string {
  return parseTypedWasmError(String(e)).message;
}

export interface DocumentLifecycleDeps {
  /** Rust `save_scene` write; resolves with the persisted receipt. */
  saveScene: (name: string) => Promise<SaveSceneReceiptLike & { path: string }>;
  /** Re-observe the scene list; resolves with the published observation. */
  refreshScenes: () => Promise<SceneListObservation>;
  /** Re-read the focused scene document. */
  refreshScene: () => Promise<void>;
  /** Bridge `load_project` (rebuilds the registry from OPFS). */
  loadProject: () => Promise<unknown>;
  /** Mount a bundled sample's files into OPFS; never throws. */
  mountSample: (id: SampleId) => Promise<{ ok: boolean; errors: string[] }>;
  /** Display label for a sample id (success toast). */
  sampleLabel: (id: SampleId) => string;
  addToast: (message: string, severity?: ToastSeverity) => unknown;
  /** Selection intent snapshot at this instant (TASK-512). */
  captureSelectionIntent: () => SelectionIntentSnapshot;
  /** True when the selection set moved since `before` (TASK-512). */
  selectionMovedSince: (before: SelectionIntentSnapshot) => boolean;
  /** Bump the document generation (reload replaced the document). */
  bumpDocumentGeneration: () => void;
  /** Clear the selection after a reload that replaced the document. */
  clearSelectionAfterReload: () => void;
  /** Open the no-saved-project empty state (TASK-542). */
  onNoSavedProject: () => void;
  /** Console confirmation after a confirmed save (`Saved to …`). */
  logSaved: (path: string) => void;
  // ── backup restore (TASK-523) ────────────────────────────────────
  ensureStorageQuota: (totalBytes: number) => Promise<void>;
  backupPayloadBytes: (validated: ValidatedBackup) => number;
  restoreBackupToOpfs: (
    validated: ValidatedBackup,
  ) => Promise<{ written: number; deleted: number }>;
  /** Rehydrate the engine mirror from OPFS when the export exists. */
  rehydrateProjectStore: () => Promise<void>;
  getEditorMode: () => EditorMode;
  closeAssetDocument: () => void;
  clearActiveAssetPath: () => void;
  setEditorMode: (mode: EditorMode) => void;
}

/**
 * Save / load / open-sample / restore-backup workflows for the
 * scene document. Stateless: every method reads fresh state
 * through its deps, so one instance serves every render.
 */
export class DocumentLifecycleController {
  private readonly deps: DocumentLifecycleDeps;

  constructor(deps: DocumentLifecycleDeps) {
    this.deps = deps;
  }

  /**
   * TASK-357: one save path behind the modal confirm and Ctrl+S.
   * TASK-504 (R12-A): the save confirms over the PERSISTED receipt
   * returned by the Rust write itself (`sceneSave` →
   * `SaveSceneReceipt`: destination + scene id + persisted focus
   * revision + post-write focus state). No `load_project` runs as a
   * save side effect: reloading rebuilt EVERY registry entry from
   * disk with fresh logs and replaced the focused document, which
   * discarded another tab's in-flight edits/history (and this
   * scene's post-snapshot edits) before confirmation even looked.
   * The Rust save now registers/baselines only the destination and
   * stamps/cleans the focus only when it still is the persisted
   * revision; the frontend re-reads only the scene LIST (registry
   * observation) and confirms the receipt against it.
   *
   * Resolves true only when the save fully confirmed, so chained
   * continuations (save-and-switch) never proceed on a failed or
   * superseded save. Refusal causes are typed
   * (`confirmSaveReceipt`): receipt-destination mismatch, draft
   * advanced during the write (snapshot persisted, draft still
   * dirty), dirty-again entry, unobserved registration, stale/
   * error observation. Every refusal preserves dirty and never
   * navigates.
   */
  saveSceneByName = async (name: string): Promise<boolean> => {
    const { saveScene, refreshScenes, refreshScene, addToast, logSaved } =
      this.deps;
    let receipt;
    try {
      receipt = await saveScene(name);
    } catch (e) {
      addToast(`Save failed: ${e}`, "error");
      return false;
    }
    const observation = await refreshScenes();
    const verdict = confirmSaveReceipt(receipt, name, observation);
    if (!verdict.confirmed) {
      const message =
        verdict.cause === "receipt-mismatch"
          ? `Save failed: the persisted receipt does not match scene "${name}" — nothing was confirmed and your edits are preserved; save again`
          : verdict.cause === "draft-advanced"
            ? `Saved a snapshot of "${name}" to ${receipt.path}, but you kept editing during the save — the current draft is still unsaved; save again when ready`
            : verdict.cause === "dirty-after-save"
              ? `Saved scene "${name}" to ${receipt.path}, but the document changed right after saving so it is dirty again — keep editing and save again`
              : verdict.cause === "stale-or-error"
                ? `Saved scene "${name}" to ${receipt.path}, but the scene list could not be observed (${observation.error ?? "stale"}) — save again to confirm`
                : `Saved scene "${name}" to ${receipt.path}, but no registered scene "${name}" was observed after saving — save again to confirm`;
      addToast(message, "error");
      return false;
    }
    await refreshScene();
    logSaved(receipt.path);
    addToast(`Saved scene "${name}"`, "success");
    return true;
  };

  /**
   * Shared post-open sequence (TASK-512/537): re-observe the scene
   * list and the focused document, bump the document generation so
   * no older flight can write into the replaced document, and
   * clear the selection only when the user did not move it during
   * the flight (`intentBefore` was captured before the open).
   */
  reloadAfterOpen = async (
    intentBefore: SelectionIntentSnapshot,
  ): Promise<void> => {
    const {
      refreshScenes,
      refreshScene,
      bumpDocumentGeneration,
      selectionMovedSince,
      clearSelectionAfterReload,
    } = this.deps;
    await refreshScenes();
    await refreshScene();
    bumpDocumentGeneration();
    if (!selectionMovedSince(intentBefore)) {
      clearSelectionAfterReload();
    }
  };

  /**
   * Load / reload the saved project from OPFS (menu Load). The
   * coded no-saved-project absence opens the empty state instead
   * of an error toast (TASK-542/TASK-709); any other failure keeps
   * the error toast with the typed cause.
   */
  loadProject = async (): Promise<void> => {
    const { loadProject, captureSelectionIntent, addToast, onNoSavedProject } =
      this.deps;
    const intentBefore = captureSelectionIntent();
    try {
      await loadProject();
      // TASK-537: load_project rebuilds the whole registry from
      // OPFS (every persisted scene, not just the active one), so
      // the tab list must re-observe in the same beat instead of
      // waiting on the event/poll safety net.
      await this.reloadAfterOpen(intentBefore);
    } catch (e) {
      if (isNoSavedProjectError(e)) {
        onNoSavedProject();
        return;
      }
      addToast(`Load project failed: ${loadErrorMessage(e)}`, "error");
    }
  };

  /**
   * TASK-148: open a registered repo example (e.g. demo-plataformas)
   * from the GUI. Mounts the example files into OPFS (textures via
   * the GUI import path), rehydrates the engine mirror, then runs
   * the same load_project + refresh sequence as `loadProject`. Raw
   * continuation — the dirty-guard resolutions land here directly,
   * mirroring switchSceneNow vs handleTabClick. The guarded public
   * entry (TASK-538) stays in the hook.
   */
  openSampleNow = async (id: SampleId): Promise<void> => {
    const {
      mountSample,
      sampleLabel,
      loadProject,
      captureSelectionIntent,
      addToast,
    } = this.deps;
    const mountResult = await mountSample(id);
    if (!mountResult.ok) {
      addToast(
        `Open example failed: ${mountResult.errors.join("; ")}`,
        "error",
      );
      return;
    }
    const intentBefore = captureSelectionIntent();
    try {
      await loadProject();
      await this.reloadAfterOpen(intentBefore);
      addToast(`Opened ${sampleLabel(id)} example`, "success");
    } catch (e) {
      addToast(`Open example failed: ${loadErrorMessage(e)}`, "error");
    }
  };

  /**
   * TASK-523: write a validated backup into OPFS and reload the
   * restored project as the active document. The caller
   * (`ProjectBackupController`) owns validation, the dirty-guard
   * chain and the replacement confirmation; this is the terminal
   * write+reload step they converge on. A code draft / asset
   * document open over the replaced files would keep showing the
   * OLD project text, so those modes are left (their guards
   * already resolved upstream) and scene mode is what every
   * surface then shows.
   */
  restoreBackupNow = async (validated: ValidatedBackup): Promise<void> => {
    const {
      ensureStorageQuota,
      backupPayloadBytes,
      restoreBackupToOpfs,
      rehydrateProjectStore,
      loadProject,
      captureSelectionIntent,
      addToast,
      getEditorMode,
      closeAssetDocument,
      clearActiveAssetPath,
      setEditorMode,
    } = this.deps;
    try {
      await ensureStorageQuota(backupPayloadBytes(validated));
      const { written, deleted } = await restoreBackupToOpfs(validated);
      await rehydrateProjectStore();
      const intentBefore = captureSelectionIntent();
      await loadProject();
      await this.reloadAfterOpen(intentBefore);
      if (getEditorMode() === "asset-authoring") {
        closeAssetDocument();
        clearActiveAssetPath();
      }
      if (getEditorMode() !== "scene") {
        setEditorMode("scene");
      }
      const draftNote = validated.manifest.codeDraft
        ? `, including the code draft for ${validated.manifest.codeDraft.path}`
        : "";
      const staleNote =
        deleted > 0 ? `; removed ${deleted} stale destination file(s)` : "";
      addToast(
        `Imported project backup: ${written} file(s) restored${draftNote}${staleNote}`,
        "success",
      );
    } catch (e) {
      addToast(`Import project backup failed: ${loadErrorMessage(e)}`, "error");
    }
  };
}
