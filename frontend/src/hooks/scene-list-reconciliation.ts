/**
 * TASK-493 (R11-D) — pure reconciliation of the scene tab list.
 *
 * One backend observation (registry list + registry current id +
 * active-document snapshot identity) is reconciled into the tab
 * list the UI renders, discriminating HOW the open document was
 * anchored:
 *
 * - `registered`: the backend addressed the open document by a
 *   registry id present in the observed list (its current pointer,
 *   or the snapshot's internal scene_id used as a registry key).
 *   Only this kind may direct-save (Ctrl+S / save-and-switch)
 *   without the first-save naming modal.
 * - `provisional`: the open document has NO registry entry
 *   addressed by id (pre-first-save). It renders as its own tab
 *   with a synthetic id (the snapshot scene_id) and must never be
 *   adopted into a registered entry by title equality.
 * - `nameAnchored`: display-only anchor for the post-`load_project`
 *   state where the registry current still points at the open
 *   document's internal scene_id (see `replace_active_doc`) and
 *   exactly one registered entry carries the snapshot name. It
 *   keeps TASK-454's single-tab rendering, but it is NOT an id
 *   verification: its save destination is never inferred from the
 *   anchor — first-save routes go through the naming modal.
 *
 * Title equality alone never selects a persisted destination:
 * same-title/different-id duplicates and ambiguous anchors resolve
 * to `provisional`, and a document already observed as provisional
 * (continuity by scene_id) is never re-adopted by name.
 */

export interface RegisteredSceneLike {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
}

export interface SceneSnapshotIdentity {
  name?: string;
  sceneId?: string;
}

export type SceneIdentityKind =
  "registered" | "provisional" | "nameAnchored" | "none";

export interface ReconciledScene {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
  provisional?: boolean;
  nameAnchored?: boolean;
}

export interface ReconciledSceneList {
  scenes: ReconciledScene[];
  currentId: string | null;
  currentKind: SceneIdentityKind;
}

export interface SceneListObservationInput {
  registered: RegisteredSceneLike[];
  registryCurrentId: string | null;
  snapshot: SceneSnapshotIdentity | null;
  /** Synthetic id of the provisional tab in the previous observation, if any. */
  previousProvisionalId: string | null;
}

function provisionalTab(id: string, name: string): ReconciledScene {
  return { id, name, is_dirty: false, is_active: true, provisional: true };
}

export function reconcileSceneList(
  input: SceneListObservationInput,
): ReconciledSceneList {
  const { registered, registryCurrentId, snapshot, previousProvisionalId } =
    input;

  // 1. Backend registry current addresses a listed entry by id.
  if (registryCurrentId !== null) {
    const byCurrent = registered.find((s) => s.id === registryCurrentId);
    if (byCurrent) {
      return {
        scenes: registered,
        currentId: byCurrent.id,
        currentKind: "registered",
      };
    }
  }

  // 2. Snapshot internal scene_id is itself a registry key.
  if (snapshot?.sceneId) {
    const bySceneId = registered.find((s) => s.id === snapshot.sceneId);
    if (bySceneId) {
      return {
        scenes: registered,
        currentId: bySceneId.id,
        currentKind: "registered",
      };
    }
  }

  // 3. The open document is addressed by no registry id: provisional
  //    unless the narrow display anchor below applies.
  if (snapshot?.sceneId && previousProvisionalId === snapshot.sceneId) {
    // 3a. Continuity: this doc was already observed provisional.
    //     A same-title registered entry must not adopt it now.
    return {
      scenes: [
        ...registered,
        provisionalTab(snapshot.sceneId, snapshot.name ?? snapshot.sceneId),
      ],
      currentId: snapshot.sceneId,
      currentKind: "provisional",
    };
  }

  if (
    snapshot?.name &&
    snapshot.sceneId &&
    registryCurrentId !== null &&
    registryCurrentId === snapshot.sceneId
  ) {
    // 3b. Backend current == open doc internal id, but keyed by
    //     title in the registry (post-load_project). Display-anchor
    //     only when the title is unambiguous.
    const candidates = registered.filter((s) => s.name === snapshot.name);
    if (candidates.length === 1) {
      const anchored = candidates[0];
      return {
        scenes: registered.map((s) =>
          s.id === anchored.id ? { ...s, nameAnchored: true } : s,
        ),
        currentId: anchored.id,
        currentKind: "nameAnchored",
      };
    }
    // 3b-ii. Zero candidates: unregistered doc. >1: duplicate titles
    //        with different ids — never pick one by heuristic.
    return {
      scenes: [...registered, provisionalTab(snapshot.sceneId, snapshot.name)],
      currentId: snapshot.sceneId,
      currentKind: "provisional",
    };
  }

  if (snapshot?.name) {
    // 3c. Snapshot identity without backend-current agreement: the
    //     doc still gets its tab (TASK-454 zero-tab guard), as a
    //     provisional entry addressed by its internal id.
    const sid = registryCurrentId ?? snapshot.sceneId ?? snapshot.name;
    return {
      scenes: [...registered, provisionalTab(sid, snapshot.name)],
      currentId: sid,
      currentKind: "provisional",
    };
  }

  if (registryCurrentId !== null) {
    // 3d. Registry current with no snapshot readable: keep the
    //     historical synthetic tab so the current scene stays visible.
    return {
      scenes: [
        ...registered,
        provisionalTab(registryCurrentId, registryCurrentId),
      ],
      currentId: registryCurrentId,
      currentKind: "provisional",
    };
  }

  return { scenes: [...registered], currentId: null, currentKind: "none" };
}

/**
 * Whether the current tab may save directly under its registered
 * name. Only an id-verified `registered` anchor qualifies;
 * `provisional` and `nameAnchored` route to the first-save naming
 * modal (with Cancel), exactly like Save As.
 */
export function canDirectSave(kind: SceneIdentityKind): boolean {
  return kind === "registered";
}

export type SaveConfirmation =
  | { confirmed: true; registeredId: string }
  | {
      confirmed: false;
      cause: "not-registered" | "dirty-after-save" | "stale-or-error";
    };

/**
 * TASK-493 AC1: a first save is confirmed only when the coherent
 * post-save observation holds the REGISTERED identity (backend id)
 * for the chosen name, clean. Observation failure (stale/error),
 * a still-provisional/absent entry, or a document edited during
 * the save (entry dirty again) all refuse confirmation so the
 * caller surfaces a typed failure and preserves dirty instead of
 * claiming success over an unobserved or superseded revision.
 */
/**
 * TASK-504 (R12-A): the typed receipt returned by the Rust
 * `save_scene` write itself (see `services/scenes.ts:sceneSave`).
 * `persistedRevision` is the focus revision captured with the
 * snapshot that was written; `focusState` reports how the focus
 * related to that snapshot once the deferred write landed.
 */
export interface SaveSceneReceiptLike {
  path: string;
  name: string;
  sceneId: string;
  persistedRevision: number;
  currentRevision: number;
  currentSceneId: string | null;
  focusState: "current" | "advanced" | "otherScene" | "none";
}

export type SaveReceiptConfirmation =
  | {
      confirmed: true;
      registeredId: string;
      focusState: "current" | "otherScene" | "none";
    }
  | {
      confirmed: false;
      cause:
        | "receipt-mismatch"
        | "draft-advanced"
        | "dirty-after-save"
        | "not-registered"
        | "stale-or-error";
    };

/**
 * TASK-504 (R12-A): confirm a save from the PERSISTED receipt, not
 * from a project reload. The receipt's destination identity must
 * match the requested save, and the destination entry must be
 * observed registered in the (list-only) post-save observation:
 *
 * - `advanced` (edited during the write): the snapshot IS persisted,
 *   but the draft ahead of it is not — refused as `draft-advanced`
 *   so the caller surfaces the distinction and preserves dirty;
 *   continuations must not navigate as if the draft were saved.
 * - `current` but the observed entry is dirty again: an edit landed
 *   between the Rust confirmation and the observation —
 *   `dirty-after-save`, same refusal.
 * - `otherScene` / `none`: the persisted scene is confirmed; the
 *   user moved on during the write and that focus is none of this
 *   save's business.
 */
export function confirmSaveReceipt(
  receipt: SaveSceneReceiptLike,
  expectedName: string,
  observation: {
    scenes: ReadonlyArray<{
      id: string;
      is_dirty: boolean;
      provisional?: boolean;
    }>;
    error: string | null;
    stale: boolean;
  },
): SaveReceiptConfirmation {
  if (
    receipt.name !== expectedName ||
    typeof receipt.sceneId !== "string" ||
    receipt.sceneId.length === 0 ||
    !Number.isFinite(receipt.persistedRevision) ||
    receipt.persistedRevision < 0
  ) {
    return { confirmed: false, cause: "receipt-mismatch" };
  }
  if (receipt.focusState === "advanced") {
    return { confirmed: false, cause: "draft-advanced" };
  }
  if (observation.error !== null || observation.stale) {
    return { confirmed: false, cause: "stale-or-error" };
  }
  const entry = observation.scenes.find(
    (s) => s.id === receipt.name && !s.provisional,
  );
  if (!entry) {
    return { confirmed: false, cause: "not-registered" };
  }
  if (receipt.focusState === "current" && entry.is_dirty) {
    return { confirmed: false, cause: "dirty-after-save" };
  }
  return {
    confirmed: true,
    registeredId: entry.id,
    focusState: receipt.focusState,
  };
}

export function confirmSavedScene(
  observation: {
    scenes: ReadonlyArray<{
      id: string;
      is_dirty: boolean;
      provisional?: boolean;
    }>;
    error: string | null;
    stale: boolean;
  },
  chosenName: string,
): SaveConfirmation {
  if (observation.error !== null || observation.stale) {
    return { confirmed: false, cause: "stale-or-error" };
  }
  const entry = observation.scenes.find(
    (s) => s.id === chosenName && !s.provisional,
  );
  if (!entry) {
    return { confirmed: false, cause: "not-registered" };
  }
  if (entry.is_dirty) {
    return { confirmed: false, cause: "dirty-after-save" };
  }
  return { confirmed: true, registeredId: entry.id };
}
