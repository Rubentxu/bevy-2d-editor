/**
 * Discriminated pending-navigation intents (TASK-720, R26 b13).
 *
 * Before b13 the scene dirty guard rode magic strings in a single
 * `PendingSwitch.id` slot — a scene id, `sample:<SampleId>`, or
 * `import-backup` — plus a second sentinel slot for the
 * naming-modal deferral (`play-window-581`), with the payloads in
 * separate refs (the validated backup bytes, the native-window
 * mode) and the destination re-read from a render closure at
 * resolution time. Any interleaving could then navigate twice
 * (double-click), navigate after Cancel (a save completing after
 * the dialog closed still continued), navigate to a superseded
 * destination (a late reply trusting the closure), or resurrect a
 * payload behind an unrelated later save.
 *
 * Now one discriminated intent carries destination, payload and
 * generation together, and every resolution is claimed through
 * the shared `PendingIntentGate` (TASK-492): an intent is offered
 * atomically, begun at most once, and its continuation claimed
 * at most once by intent id. Offering a newer intent supersedes
 * the previous one outright; Cancel settles synchronously, so a
 * save completing afterwards claims no navigation; a failed
 * flight re-arms the same intent for retry. The document guard
 * (asset/code dialogs) uses the same gate shape: channel, target
 * and generation offered as one intent instead of a target plus
 * two independent dialog booleans.
 */
import type { PendingIntentGate } from "./code-file-intent";
import type { ValidatedBackup } from "../services/project-backup";
import type { SampleId } from "../services/sampleLoader";
import type { PlayWindowHandoffMode } from "../services/play-window-handoff";
import type { DocumentTarget } from "./useEditorWorkspaceController";

/**
 * The scene dirty-guard intent (`UnsavedChangesDialog`): what the
 * user asked for before the guard interrupted, carried whole so
 * Save, Discard and Cancel resolve to exactly this destination
 * with exactly this payload — never a re-decoded id string.
 */
export type SceneGuardIntent =
  | {
      intentId: number;
      kind: "scene-switch";
      sceneId: string;
      sourceName: string;
    }
  | {
      intentId: number;
      kind: "open-sample";
      sampleId: SampleId;
      sourceName: string;
    }
  | {
      intentId: number;
      kind: "import-backup";
      backup: ValidatedBackup;
      sourceName: string;
    };

/**
 * The deferred intent behind the first-save naming modal: the
 * guard's Save route for a scene with no registered identity
 * (TASK-493), the validated-backup import continuation
 * (TASK-523), and the save-first native-window package
 * (TASK-581) all ride this one slot, payload included.
 */
export type AfterSaveIntent =
  | { intentId: number; kind: "scene-switch"; sceneId: string }
  | { intentId: number; kind: "open-sample"; sampleId: SampleId }
  | { intentId: number; kind: "import-backup"; backup: ValidatedBackup }
  | { intentId: number; kind: "play-window"; mode: PlayWindowHandoffMode };

/** Which document's dirty guard is open (asset slot vs code draft). */
export type DocumentGuardChannel = "asset" | "code";

/**
 * The document-guard intent (`AssetUnsavedChangesDialog` /
 * `CodeUnsavedChangesDialog`): the guard channel and the deferred
 * `DocumentTarget` are offered together — no state where a target
 * exists without its dialog, or a dialog without its target.
 */
export interface DocumentGuardIntent {
  intentId: number;
  channel: DocumentGuardChannel;
  target: DocumentTarget | null;
}

export type SceneGuardGate = PendingIntentGate<SceneGuardIntent>;
export type AfterSaveGate = PendingIntentGate<AfterSaveIntent>;
export type DocumentGuardGate = PendingIntentGate<DocumentGuardIntent>;

// ── constructors (generation comes from the caller's monotonic seq) ──

export function sceneSwitchIntent(
  intentId: number,
  sceneId: string,
  sourceName: string,
): SceneGuardIntent {
  return { intentId, kind: "scene-switch", sceneId, sourceName };
}

export function openSampleIntent(
  intentId: number,
  sampleId: SampleId,
  sourceName: string,
): SceneGuardIntent {
  return { intentId, kind: "open-sample", sampleId, sourceName };
}

export function importBackupIntent(
  intentId: number,
  backup: ValidatedBackup,
  sourceName: string,
): SceneGuardIntent {
  return { intentId, kind: "import-backup", backup, sourceName };
}

export function afterSaveSceneSwitchIntent(
  intentId: number,
  sceneId: string,
): AfterSaveIntent {
  return { intentId, kind: "scene-switch", sceneId };
}

export function afterSaveOpenSampleIntent(
  intentId: number,
  sampleId: SampleId,
): AfterSaveIntent {
  return { intentId, kind: "open-sample", sampleId };
}

export function afterSaveImportBackupIntent(
  intentId: number,
  backup: ValidatedBackup,
): AfterSaveIntent {
  return { intentId, kind: "import-backup", backup };
}

export function afterSavePlayWindowIntent(
  intentId: number,
  mode: PlayWindowHandoffMode,
): AfterSaveIntent {
  return { intentId, kind: "play-window", mode };
}

/**
 * Transfer a resolved scene-guard intent into the after-save
 * slot (the naming-modal route): destination and payload travel
 * by reference under the new generation, so the guard's claim
 * and the modal's claim can never act on different intents.
 */
export function afterSaveIntentFromSceneGuard(
  intentId: number,
  intent: SceneGuardIntent,
): AfterSaveIntent {
  switch (intent.kind) {
    case "scene-switch":
      return afterSaveSceneSwitchIntent(intentId, intent.sceneId);
    case "open-sample":
      return afterSaveOpenSampleIntent(intentId, intent.sampleId);
    case "import-backup":
      return afterSaveImportBackupIntent(intentId, intent.backup);
  }
}

export function documentGuardIntent(
  intentId: number,
  channel: DocumentGuardChannel,
  target: DocumentTarget | null,
): DocumentGuardIntent {
  return { intentId, channel, target };
}
