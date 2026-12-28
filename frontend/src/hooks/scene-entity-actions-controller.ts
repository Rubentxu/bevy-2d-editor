/**
 * Scene-entity use cases extracted from `useSceneHandlers`
 * (TASK-737, R26 b16; lane TASK-729, selection TASK-496/512).
 *
 * Rename / reparent / set-field / add-remove component / multi-edit
 * / create / delete and the bound-logic open used to inline in the
 * root hook between the document guards and the panel handlers.
 * They now live here whole — each expressed as the shared
 * `EntityMutationIntent` the GUI and WebMCP both consume
 * (`SceneStateController.dispatchEntityMutation`, TASK-729) — and
 * the hook only composes them (TASK-720 gates, document/selection
 * generation refs and mode navigation stay in the hook and reach
 * this controller as narrow deps). No universal controller and no
 * duplicated lane: envelope construction and effect verification
 * stay single-sourced in `scene-state-controller.ts`; this file
 * owns only GUI presentation (verified-outcome toasts) and the
 * post-verification selection/focus writes, exactly as the inline
 * handlers did. Delete keeps its distinct wires (from the shared
 * lane): one id `DeleteEntity`, many ids one atomic `Batch`.
 *
 * Headless by design (same harness as
 * `document-lifecycle-controller.test.ts`): every seam is an
 * injected dep, so `scene-entity-actions-controller.test.ts`
 * proves the exact object the hook wires against deferred fakes.
 */
import { resolveMultiEditDestinations } from "./multiSelectProjection";
import {
  createdEntityTakesSelection,
  selectionAfterVerifiedDelete,
  type EntityMutationApplication,
  type EntityMutationAuthorship,
  type EntityMutationIntent,
  type SelectionIntentSnapshot,
} from "./scene-state-controller";
import type { ToastSeverity } from "./useToasts";

/** Structural entity slice the actions read (fresh via dep). */
export interface SceneEntityLike {
  id: string;
  name: string;
  /** Parent entity id; absent at the scene root. */
  parent?: string | null;
  components: ReadonlyArray<{
    type_id: string;
    values?: Record<string, unknown>;
  }>;
}

export interface SceneEntityActionsDeps {
  /** TASK-729 shared lane (publishes + verifies in the controller). */
  dispatchEntityMutation: (
    intent: EntityMutationIntent,
    authorship: EntityMutationAuthorship,
  ) => Promise<EntityMutationApplication>;
  /** Live document entities, read fresh at dispatch time. */
  getEntities: () => ReadonlyArray<SceneEntityLike>;
  addToast: (message: string, severity?: ToastSeverity) => unknown;
  /** Re-read the focused scene document (instance-override route). */
  refreshScene: () => Promise<void>;
  /** Instance-child routing for set-field (pure id parse). */
  parseInstanceChild: (
    stableId: string,
  ) => { instance_id: string; local_id: string } | null;
  /** Persist a field edit as a component override on an instance. */
  upsertInstanceOverride: (
    instanceId: string,
    localId: string,
    typeId: string,
    fieldPath: string[],
    value: unknown,
  ) => Promise<unknown>;
  /** Selection intent snapshot at this instant (TASK-496/512). */
  captureIntent: () => SelectionIntentSnapshot;
  /** Selection intent current at completion time. */
  currentIntent: () => SelectionIntentSnapshot;
  clearSelection: () => void;
  setSelectedIds: (ids: Set<string>) => void;
  setSelectedEntityId: (id: string | null) => void;
  /** Carry keyboard focus to a created entity's hierarchy row. */
  focusCreated: (id: string) => void;
  /** Fresh entity id for a creation (hook supplies the template). */
  makeEntityId: () => string;
  /** Clock reading stamped on authorship envelopes. */
  now: () => number;
  /** Load a bound logic graph asset into the active slot. */
  openLogicGraphAsset: (assetId: string) => Promise<string>;
  /** Mark the pending bound-logic open for the logic editor. */
  markPendingBoundLogicOpen: (assetId: string) => void;
  /** Guarded switch to logic mode (hook-owned `requestMode`). */
  enterLogicMode: () => boolean;
}

/**
 * TASK-97: after creating an entity the selection moves to it, but
 * DOM focus used to stay wherever it was (BODY after pressing `n`,
 * the create button after a mouse click), forcing keyboard users to
 * tab from the top of the page to reach the new row. Poll once per
 * frame for the row the creation render is about to mount and focus
 * it — unless the user has already moved into a text field in the
 * meantime. Rows are already focusable (roving tabindex plus the
 * onFocus sync in HierarchyPanel), so no panel change is needed. A
 * row outside the virtualized window never mounts; the bounded
 * poll then expires silently and focus stays put.
 *
 * Moved verbatim from `useSceneHandlers` (TASK-737); the hook wires
 * it into the controller as the `focusCreated` dep.
 */
export function focusCreatedEntityRow(newId: string): void {
  if (typeof document === "undefined") return;
  const selector = `[data-testid="hierarchy-entity-${newId}"]`;
  let attempts = 0;
  const tryFocus = () => {
    const el = document.querySelector<HTMLElement>(selector);
    if (el) {
      const active = document.activeElement as HTMLElement | null;
      const typing = active?.closest(
        'input,textarea,select,[contenteditable="true"]',
      );
      if (!typing) el.focus();
      return;
    }
    if (++attempts < 120) requestAnimationFrame(tryFocus);
  };
  requestAnimationFrame(tryFocus);
}

/**
 * TASK-729 GUI presentation of one shared entity-mutation
 * application. Returns true when the caller may proceed with its
 * post-verification side effects (selection/focus writes);
 * otherwise surfaces the verified cause once as an error toast
 * and returns false, so no caller can claim success — or move
 * selection/focus — without an observed postcondition.
 *
 * `confirmed` and `no_op` both proceed: a no-op means the
 * requested state already held before dispatch and the revision
 * did not advance, i.e. the dispatch snapshot just published by
 * the controller lane shows exactly the requested state and no
 * mutation is being claimed (the WebMCP lane, which must accredit
 * mutations to a remote caller, still refuses it as
 * `effect_no_op`). Custody-blocked and observation-failed
 * applications dispatched nothing; their toasts say so.
 *
 * Moved verbatim from `useSceneHandlers` (TASK-737).
 */
export function entityMutationProceeded(
  application: EntityMutationApplication,
  label: string,
  addToast: (message: string, severity?: ToastSeverity) => unknown,
): boolean {
  if (application.status === "custody_pending") {
    addToast(`${label} failed: ${application.cause}`, "error");
    return false;
  }
  if (application.status === "observation_failed") {
    const observation = application.observation;
    const detail =
      observation.status === "ok"
        ? "no scene document is open"
        : observation.status === "unstable"
          ? "scene kept moving during observation"
          : observation.status === "contended"
            ? `editor session ${observation.access}`
            : observation.error;
    addToast(
      `${label} failed: could not observe the scene before dispatch (${detail}); command did not run`,
      "error",
    );
    return false;
  }
  const outcome = application.outcome;
  if (outcome.kind === "confirmed" || outcome.kind === "no_op") {
    return true;
  }
  const unavailable = outcome.kind === "error" && outcome.unavailable;
  addToast(
    `${label} ${unavailable ? "unavailable" : "failed"}: ${outcome.cause}`,
    "error",
  );
  return false;
}

/**
 * Scene-entity actions for the GUI. Stateless: every method reads
 * fresh state through its deps, so one instance serves every
 * render. Method bodies are the pre-extraction hook handlers
 * verbatim, with context reads routed through the deps.
 */
export class SceneEntityActionsController {
  private readonly deps: SceneEntityActionsDeps;

  constructor(deps: SceneEntityActionsDeps) {
    this.deps = deps;
  }

  /** Apply a verified-delete selection result (null = write nothing). */
  private applyVerifiedSelection(nextSelection: string[] | null): void {
    if (nextSelection === null) return;
    if (nextSelection.length === 0) this.deps.clearSelection();
    else this.deps.setSelectedIds(new Set(nextSelection));
  }

  rename = async (entityId: string, newName: string): Promise<void> => {
    const { dispatchEntityMutation, addToast, now } = this.deps;
    // TASK-540 AC3: an empty/whitespace entity name is rejected
    // here (single dispatch choke point) so inspector and
    // hierarchy can never diverge on it; the Inspector field
    // additionally reverts its draft with an inline message.
    if (newName.trim() === "") {
      addToast("Rename failed: entity name must not be empty", "error");
      return;
    }
    // TASK-729: shared lane — the rename is verified against
    // the returned document (new name present) before this
    // handler stays silent; a no-effect reply now surfaces
    // instead of looking like success.
    const application = await dispatchEntityMutation(
      { kind: "rename", entityId, newName },
      { authorship: "user", timestamp: now() },
    );
    entityMutationProceeded(application, "Rename", addToast);
  };

  // TASK-16: HierarchyPanel drag intent → shared entity lane
  // (TASK-729; the SceneApi envelope builder it replaces is the
  // same wire, now built by `buildEntityMutationCommand`).
  // Rust rejects cycles / unknown ids; surface that via toast (same
  // channel as rename) instead of swallowing it.
  reparent = async (
    entityId: string,
    newParent: string | null,
  ): Promise<void> => {
    const { dispatchEntityMutation, getEntities, addToast, now } = this.deps;
    const application = await dispatchEntityMutation(
      {
        kind: "reparent",
        entityId,
        newParentId: newParent,
        oldParentId:
          getEntities().find((e) => e.id === entityId)?.parent ?? null,
      },
      { authorship: "user", timestamp: now() },
    );
    entityMutationProceeded(application, "Reparent", addToast);
  };

  setField = async (
    entityId: string,
    typeId: string,
    fieldPath: string,
    value: unknown,
  ): Promise<void> => {
    const {
      dispatchEntityMutation,
      addToast,
      parseInstanceChild,
      upsertInstanceOverride,
      refreshScene,
      now,
    } = this.deps;
    // TASK-79: instance children are not materialized in doc.entities
    // (PlaceInstance only registers the SceneInstance), so a
    // SetComponentField here would target a non-existent doc entity
    // and be lost. Route the edit to a real ComponentOverride via
    // upsert_override_wasm instead: it persists in the saved scene
    // document inside the instance and survives reload.
    const instanceChild = parseInstanceChild(entityId);
    if (instanceChild) {
      try {
        await upsertInstanceOverride(
          instanceChild.instance_id,
          instanceChild.local_id,
          typeId,
          fieldPath.split("."),
          value,
        );
        await refreshScene();
      } catch (e) {
        addToast(`Set instance field failed: ${e}`, "error");
      }
      return;
    }
    const application = await dispatchEntityMutation(
      { kind: "setField", entityId, typeId, fieldPath, value },
      { authorship: "user", timestamp: now() },
    );
    entityMutationProceeded(application, "Set field", addToast);
  };

  removeComponent = async (entityId: string, typeId: string): Promise<void> => {
    const { dispatchEntityMutation, addToast, now } = this.deps;
    const application = await dispatchEntityMutation(
      { kind: "removeComponent", entityId, typeId },
      { authorship: "user", timestamp: now() },
    );
    entityMutationProceeded(application, "Remove component", addToast);
  };

  setFieldOnMultiple = async (
    entityIds: string[],
    typeId: string,
    fieldPath: string,
    value: unknown,
  ): Promise<void> => {
    const { dispatchEntityMutation, getEntities, addToast, now } = this.deps;
    if (entityIds.length === 0) return;
    // TASK-474: destinations = requested entities, in document order
    // and deduplicated, that own the component AND carry the field's
    // top-level key (absent != null; the inspector never offers group
    // edits for unavailable fields — this is the defensive mirror,
    // shared with TASK-475's Rust alignment). Set-based membership:
    // no linear `includes` scan per entity.
    const owningIds = resolveMultiEditDestinations(
      getEntities(),
      entityIds,
      typeId,
      fieldPath,
    );
    if (owningIds.length === 0) {
      addToast("No selected entities own that component.", "error");
      return;
    }
    const application = await dispatchEntityMutation(
      {
        kind: "setFieldMultiple",
        entityIds: owningIds,
        typeId,
        fieldPath,
        value,
      },
      {
        authorship: "user",
        timestamp: now(),
        rationale: `Multi-edit ${typeId}.${fieldPath} on ${owningIds.length} entities`,
      },
    );
    entityMutationProceeded(application, "Set field on multiple", addToast);
  };

  addComponent = async (
    entityId: string,
    typeId: string,
    values: Record<string, unknown> = {},
  ): Promise<void> => {
    const { dispatchEntityMutation, addToast, now } = this.deps;
    // TASK-442 + TASK-729: "no error" is not success. The shared
    // lane verifies the add against the returned document
    // (entity + component + materialized/requested fields,
    // with the no-op/indeterminate split); anything but a
    // confirmed (or observed no-op) add surfaces the cause and
    // never communicates success. A missing dispatch binding
    // stays the unavailable lane (TASK-442 AC1).
    const application = await dispatchEntityMutation(
      { kind: "addComponent", entityId, typeId, values },
      { authorship: "user", timestamp: now() },
    );
    entityMutationProceeded(application, "Add component", addToast);
  };

  // TASK-472: a rejected delete (explicit error, or a no-error
  // reply whose snapshot still carries the entity) leaves the
  // selection intact with a single error toast — the selection
  // update below runs only after the returned document verifies
  // the removal. TASK-496: the verified removal is semantic —
  // only the deleted id leaves the selection current at
  // completion (a selection made during the flight survives); a
  // document switch during the flight leaves the new document's
  // selection untouched.
  deleteEntity = async (id: string): Promise<void> => {
    const { dispatchEntityMutation, addToast, captureIntent, currentIntent } =
      this.deps;
    if (!id) return;
    const intentBefore = captureIntent();
    // TASK-729: shared lane (single id keeps the `DeleteEntity`
    // wire). Only a confirmed — or observed no-op, where the id
    // was already absent — deletion may clean the selection.
    const application = await dispatchEntityMutation(
      { kind: "delete", entityIds: [id] },
      { authorship: "keyboard", timestamp: this.deps.now() },
    );
    if (!entityMutationProceeded(application, "Delete entity", addToast)) {
      return;
    }
    this.applyVerifiedSelection(
      selectionAfterVerifiedDelete(intentBefore, currentIntent(), [id]),
    );
  };

  deleteEntities = async (ids: Iterable<string>): Promise<void> => {
    const { dispatchEntityMutation, addToast, captureIntent, currentIntent } =
      this.deps;
    const arr = Array.from(ids);
    if (arr.length === 0) return;
    const intentBefore = captureIntent();
    // TASK-729: shared lane (many ids keep the atomic `Batch`
    // wire). Only a confirmed — or observed no-op — deletion
    // may clean the selection.
    const application = await dispatchEntityMutation(
      { kind: "delete", entityIds: arr },
      { authorship: "keyboard", timestamp: this.deps.now() },
    );
    if (!entityMutationProceeded(application, "Delete entities", addToast)) {
      return;
    }
    // TASK-496: semantic removal (see deleteEntity) —
    // only the verified-deleted ids leave the current
    // selection; a document switch during the flight writes
    // nothing.
    this.applyVerifiedSelection(
      selectionAfterVerifiedDelete(intentBefore, currentIntent(), arr),
    );
  };

  createEntity = async (): Promise<void> => {
    const {
      dispatchEntityMutation,
      getEntities,
      addToast,
      captureIntent,
      currentIntent,
      setSelectedEntityId,
      focusCreated,
      makeEntityId,
      now,
    } = this.deps;
    let maxSuffix = 0;
    const re = /^Entity (\d+)$/;
    for (const e of getEntities()) {
      const m = re.exec(e.name);
      if (m) {
        const n = parseInt(m[1], 10);
        if (!Number.isNaN(n) && n > maxSuffix) maxSuffix = n;
      }
    }
    const newName = `Entity ${maxSuffix + 1}`;
    const newId = makeEntityId();
    const intentBefore = captureIntent();
    // TASK-358: the CTA creates a *visible* entity in one click.
    // The template is exactly the manual path (Add Component with
    // empty values): the bridge materializes the schema defaults
    // for Transform2D (origin) and Sprite2D (white quad, Center)
    // on the CreateEntity arm just like on AddComponent, so no
    // sprite shape is invented here. One atomic CreateEntity keeps
    // undo a single step (inverse: DeleteEntity).
    // TASK-729: shared lane. The visible-starter template above
    // stays GUI policy, passed as the intention's components.
    const application = await dispatchEntityMutation(
      {
        kind: "create",
        entityId: newId,
        name: newName,
        components: [
          { type_id: "editor.Transform2D", values: {} },
          { type_id: "editor.Sprite2D", values: {} },
        ],
      },
      { authorship: "user", timestamp: now() },
    );
    // TASK-472: only a document-verified creation may move the
    // selection or request focus for the new row. A rejected (or
    // no-effect) create leaves both untouched with one error
    // toast — never select/focus an id the document does not hold.
    if (!entityMutationProceeded(application, "Create entity", addToast)) {
      return;
    }
    // TASK-496: selection + focus move to the new row only when
    // nobody touched the intent during the flight. A selection
    // change or a document switch meanwhile wins — the entity
    // still lands in the document above.
    if (createdEntityTakesSelection(intentBefore, currentIntent())) {
      setSelectedEntityId(newId);
      // TASK-97: carry keyboard focus to the new row.
      focusCreated(newId);
    }
  };

  // TASK-156 (F-11/P-08): "Open Logic" must land on the graph already
  // bound to the entity, not on the recipe picker. Resolve the bound
  // asset from the entity's `editor.LogicBinding` component, load it
  // into the backend active slot, and mark it as the pending bound
  // open so LogicGraphEditor skips the picker for exactly that graph.
  // No binding asset (or a failed load) keeps the picker destination:
  // the user still has to choose a recipe (AC2). The mode switch
  // itself stays guarded in the hook (`enterLogicMode` dep).
  openBoundLogic = async (entityId: string): Promise<void> => {
    const {
      getEntities,
      openLogicGraphAsset,
      markPendingBoundLogicOpen,
      addToast,
      enterLogicMode,
    } = this.deps;
    const entity = getEntities().find((e) => e.id === entityId);
    const binding = entity?.components.find(
      (c) =>
        c.type_id === "editor.LogicBinding" ||
        c.type_id.startsWith("LogicBinding"),
    );
    const assetId =
      typeof binding?.values?.asset_id === "string" &&
      binding.values.asset_id !== ""
        ? binding.values.asset_id
        : null;
    if (assetId !== null) {
      try {
        await openLogicGraphAsset(assetId);
        markPendingBoundLogicOpen(assetId);
      } catch (e) {
        addToast(
          `Could not open bound logic graph "${assetId}": ${
            e instanceof Error ? e.message : String(e)
          }`,
          "error",
        );
      }
    }
    enterLogicMode();
  };
}
