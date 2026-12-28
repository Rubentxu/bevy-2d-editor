/**
 * Headless node proof for the scene-entity actions (TASK-737,
 * R26 b16). Bundled and run by the shared TASK-403 Node runner,
 * same harness as `document-lifecycle-controller.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is a React hook and this repo
 * has no hook-rendering harness. The GUI presentation of the
 * shared entity-mutation lane (TASK-729) and its post-verification
 * selection/focus writes (TASK-472/496) used to inline there; they
 * now live in `SceneEntityActionsController` — the exact object
 * the hook wires — so the semantics (verified-outcome toasts,
 * Delete/Batch wires untouched, semantic selection cleanup,
 * create select+focus gating, bound-logic resolution) are proven
 * here against deferred fakes. The lane itself stays proven in
 * `scene-state-controller.test.ts`; nothing is duplicated here.
 *
 * Scenarios:
 * - presentation: confirmed/no_op proceed silently; error,
 *   unavailable, custody and observation failures toast once with
 *   the verified cause and never proceed
 * - rename/reparent/set-field/remove/multi/add: intent +
 *   authorship shape (pinned clock), empty-rename rejection,
 *   instance-child override route, multi-edit destinations via
 *   the real resolver, no-owner refusal
 * - delete single/batch: confirmed cleans only the verified ids
 *   from the CURRENT selection; rejected leaves it intact;
 *   a document switch during the flight writes nothing
 * - create: suffix scan + visible-starter template; verified +
 *   untouched intent selects and focuses; moved intent or
 *   rejection never does
 * - bound logic: binding resolves and opens before the guarded
 *   mode switch; absent/empty binding keeps the picker; a failed
 *   load toasts and still lands on the picker
 */

import {
  SceneEntityActionsController,
  entityMutationProceeded,
  type SceneEntityActionsDeps,
  type SceneEntityLike,
} from "./scene-entity-actions-controller";
import type {
  EntityMutationApplication,
  EntityMutationAuthorship,
  EntityMutationIntent,
  SelectionIntentSnapshot,
} from "./scene-state-controller";
import { CUSTODY_PENDING_CODE } from "../services/EditorGateway";
import type { ToastSeverity } from "./useToasts";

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

function intentSnapshot(
  overrides: Partial<SelectionIntentSnapshot> = {},
): SelectionIntentSnapshot {
  return {
    documentId: "scene-a",
    selectedIds: ["e1"],
    documentGeneration: 3,
    selectionGeneration: 5,
    ...overrides,
  };
}

function completed(
  outcome: Record<string, unknown>,
): EntityMutationApplication {
  return {
    status: "completed",
    before: { snapshot: null, revision: "1:scene-a" },
    result: {},
    outcome,
  } as unknown as EntityMutationApplication;
}

const confirmedApp = () => completed({ kind: "confirmed" });
const noOpApp = () => completed({ kind: "no_op", cause: "already there" });
const errorApp = (cause: string, unavailable = false) =>
  completed({ kind: "error", unavailable, cause });

interface Harness {
  controller: SceneEntityActionsController;
  events: string[];
  toasts: Toast[];
  intents: EntityMutationIntent[];
  authorships: EntityMutationAuthorship[];
  cleared: number;
  selectedSets: string[][];
  selectedEntity: Array<string | null>;
  focused: string[];
  upserts: Array<[string, string, string, string[], unknown]>;
  refreshed: number;
  logicOpened: string[];
  logicMarked: string[];
  logicEntered: number;
  setEntities: (next: SceneEntityLike[]) => void;
  setCurrentIntent: (next: SelectionIntentSnapshot) => void;
  setApplication: (next: EntityMutationApplication) => void;
  setParseChild: (next: SceneEntityActionsDeps["parseInstanceChild"]) => void;
  failUpsert: (next: Error | null) => void;
  failLogicOpen: (next: Error | null) => void;
}

function makeHarness(tweak: Partial<SceneEntityActionsDeps> = {}): Harness {
  const events: string[] = [];
  const toasts: Toast[] = [];
  const intents: EntityMutationIntent[] = [];
  const authorships: EntityMutationAuthorship[] = [];
  const selectedSets: string[][] = [];
  const selectedEntity: Array<string | null> = [];
  const focused: string[] = [];
  const upserts: Harness["upserts"] = [];
  const logicOpened: string[] = [];
  const logicMarked: string[] = [];
  let entities: SceneEntityLike[] = [
    {
      id: "e1",
      name: "Entity 2",
      parent: "p1",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 1, y: 2 }, rotation: 0 },
        },
      ],
    },
    {
      id: "e2",
      name: "Hero",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 0, y: 0 }, rotation: 1 },
        },
        {
          type_id: "editor.LogicBinding",
          values: { asset_id: "logic/walk" },
        },
      ],
    },
  ];
  let currentIntent = intentSnapshot();
  let application: EntityMutationApplication = confirmedApp();
  let parseChild: SceneEntityActionsDeps["parseInstanceChild"] = () => null;
  let upsertError: Error | null = null;
  let logicError: Error | null = null;
  let cleared = 0;
  let refreshed = 0;
  let logicEntered = 0;
  const deps: SceneEntityActionsDeps = {
    dispatchEntityMutation: async (intent, authorship) => {
      intents.push(intent);
      authorships.push(authorship);
      events.push(`dispatch:${intent.kind}`);
      return application;
    },
    getEntities: () => entities,
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    refreshScene: async () => {
      refreshed += 1;
      events.push("refreshScene");
    },
    parseInstanceChild: (id) => parseChild(id),
    upsertInstanceOverride: async (
      instanceId,
      localId,
      typeId,
      path,
      value,
    ) => {
      upserts.push([instanceId, localId, typeId, path, value]);
      events.push("upsert");
      if (upsertError) throw upsertError;
    },
    captureIntent: () => intentSnapshot(),
    currentIntent: () => currentIntent,
    clearSelection: () => {
      cleared += 1;
      events.push("clearSelection");
    },
    setSelectedIds: (ids) => {
      selectedSets.push([...ids]);
      events.push("setSelectedIds");
    },
    setSelectedEntityId: (id) => {
      selectedEntity.push(id);
      events.push("setSelectedEntityId");
    },
    focusCreated: (id) => {
      focused.push(id);
      events.push("focusCreated");
    },
    makeEntityId: () => "ent_new",
    now: () => 4242,
    openLogicGraphAsset: async (assetId) => {
      logicOpened.push(assetId);
      events.push("openLogic");
      if (logicError) throw logicError;
      return assetId;
    },
    markPendingBoundLogicOpen: (assetId) => {
      logicMarked.push(assetId);
      events.push("markLogic");
    },
    enterLogicMode: () => {
      logicEntered += 1;
      events.push("enterLogic");
      return true;
    },
    ...tweak,
  };
  return {
    controller: new SceneEntityActionsController(deps),
    events,
    toasts,
    intents,
    authorships,
    get cleared() {
      return cleared;
    },
    selectedSets,
    selectedEntity,
    focused,
    upserts,
    get refreshed() {
      return refreshed;
    },
    logicOpened,
    logicMarked,
    get logicEntered() {
      return logicEntered;
    },
    setEntities: (next) => {
      entities = next;
    },
    setCurrentIntent: (next) => {
      currentIntent = next;
    },
    setApplication: (next) => {
      application = next;
    },
    setParseChild: (next) => {
      parseChild = next;
    },
    failUpsert: (next) => {
      upsertError = next;
    },
    failLogicOpen: (next) => {
      logicError = next;
    },
  };
}

async function main(): Promise<void> {
  // ── presentation: entityMutationProceeded ─────────────────────
  {
    const toasts: Toast[] = [];
    const record = (m: string, s?: ToastSeverity) => {
      toasts.push({ message: m, severity: s });
    };
    check(
      entityMutationProceeded(confirmedApp(), "Rename", record) === true &&
        toasts.length === 0,
      "proceeded: confirmed proceeds silently",
    );
    check(
      entityMutationProceeded(noOpApp(), "Rename", record) === true &&
        toasts.length === 0,
      "proceeded: observed no_op proceeds silently (GUI lane)",
    );
    check(
      entityMutationProceeded(errorApp("core said no"), "Rename", record) ===
        false &&
        toasts.length === 1 &&
        toasts[0].message === "Rename failed: core said no" &&
        toasts[0].severity === "error",
      "proceeded: plain error toasts the verified cause once",
    );
    toasts.length = 0;
    check(
      entityMutationProceeded(
        errorApp("export not available", true),
        "Rename",
        record,
      ) === false &&
        toasts[0].message === "Rename unavailable: export not available",
      "proceeded: unavailable error uses the unavailable label",
    );
    toasts.length = 0;
    const custody = {
      status: "custody_pending",
      cause: "custody holds scene-a",
      code: CUSTODY_PENDING_CODE,
    } as unknown as EntityMutationApplication;
    check(
      entityMutationProceeded(custody, "Delete entity", record) === false &&
        toasts[0].message === "Delete entity failed: custody holds scene-a",
      "proceeded: custody-blocked toasts and never proceeds",
    );
    toasts.length = 0;
    const noDoc = {
      status: "observation_failed",
      observation: { status: "ok", snapshot: null, revision: null },
    } as unknown as EntityMutationApplication;
    check(
      entityMutationProceeded(noDoc, "Rename", record) === false &&
        toasts[0].message ===
          "Rename failed: could not observe the scene before dispatch (no scene document is open); command did not run",
      "proceeded: ok-but-empty observation names the missing document",
    );
    toasts.length = 0;
    const unstable = {
      status: "observation_failed",
      observation: { status: "unstable" },
    } as unknown as EntityMutationApplication;
    check(
      entityMutationProceeded(unstable, "Rename", record) === false &&
        toasts[0].message.includes("scene kept moving during observation"),
      "proceeded: unstable observation names the moving scene",
    );
    toasts.length = 0;
    const contended = {
      status: "observation_failed",
      observation: { status: "contended", access: "busy" },
    } as unknown as EntityMutationApplication;
    check(
      entityMutationProceeded(contended, "Rename", record) === false &&
        toasts[0].message.includes("editor session busy"),
      "proceeded: contended observation names the session access",
    );
    toasts.length = 0;
    const obsError = {
      status: "observation_failed",
      observation: { status: "error", error: "bridge blew up" },
    } as unknown as EntityMutationApplication;
    check(
      entityMutationProceeded(obsError, "Rename", record) === false &&
        toasts[0].message.includes("(bridge blew up)"),
      "proceeded: error observation surfaces its own message",
    );
  }

  // ── rename ────────────────────────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.rename("e1", "   ");
    eq(h.intents, [], "rename: whitespace name dispatches nothing");
    eq(
      h.toasts,
      [
        {
          message: "Rename failed: entity name must not be empty",
          severity: "error",
        },
      ],
      "rename: whitespace name rejected at the choke point",
    );
  }
  {
    const h = makeHarness();
    await h.controller.rename("e1", "Heroine");
    eq(
      h.intents,
      [{ kind: "rename", entityId: "e1", newName: "Heroine" }],
      "rename: intent carries entity + new name",
    );
    eq(
      h.authorships,
      [{ authorship: "user", timestamp: 4242 }],
      "rename: user authorship with the pinned clock",
    );
    eq(h.toasts, [], "rename: confirmed rename stays silent");
  }
  {
    const h = makeHarness();
    h.setApplication(errorApp("name clash in core"));
    await h.controller.rename("e1", "Heroine");
    eq(
      h.toasts,
      [{ message: "Rename failed: name clash in core", severity: "error" }],
      "rename: rejected rename surfaces the verified cause",
    );
  }

  // ── reparent ──────────────────────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.reparent("e1", null);
    eq(
      h.intents,
      [
        {
          kind: "reparent",
          entityId: "e1",
          newParentId: null,
          oldParentId: "p1",
        },
      ],
      "reparent: to root resolves the current parent for the inverse",
    );
  }
  {
    const h = makeHarness();
    await h.controller.reparent("e2", "p9");
    eq(
      h.intents,
      [
        {
          kind: "reparent",
          entityId: "e2",
          newParentId: "p9",
          oldParentId: null,
        },
      ],
      "reparent: root entity sends explicit null old_parent (GUI wire)",
    );
    const h2 = makeHarness();
    h2.setApplication(errorApp("cycle rejected"));
    await h2.controller.reparent("e1", "e1");
    eq(
      h2.toasts,
      [{ message: "Reparent failed: cycle rejected", severity: "error" }],
      "reparent: core rejection surfaces via toast, never swallowed",
    );
  }

  // ── set-field (normal + instance-child route) ─────────────────
  {
    const h = makeHarness();
    await h.controller.setField("e1", "editor.Transform2D", "rotation", 3);
    eq(
      h.intents,
      [
        {
          kind: "setField",
          entityId: "e1",
          typeId: "editor.Transform2D",
          fieldPath: "rotation",
          value: 3,
        },
      ],
      "setField: document entity goes through the shared lane",
    );
    eq(h.upserts, [], "setField: document entity never upserts an override");
  }
  {
    const h = makeHarness();
    h.setParseChild(() => ({ instance_id: "inst_9", local_id: "child" }));
    await h.controller.setField(
      "inst_9_child",
      "editor.Sprite2D",
      "color.r",
      0.5,
    );
    eq(
      h.upserts,
      [["inst_9", "child", "editor.Sprite2D", ["color", "r"], 0.5]],
      "setField: instance child routes to an override with split path",
    );
    eq(
      h.intents,
      [],
      "setField: instance child never dispatches SetComponentField",
    );
    check(h.refreshed === 1, "setField: instance override refreshes the scene");
    eq(h.toasts, [], "setField: confirmed instance override stays silent");
  }
  {
    const h = makeHarness();
    h.setParseChild(() => ({ instance_id: "inst_9", local_id: "child" }));
    h.failUpsert(new Error("override refused"));
    await h.controller.setField(
      "inst_9_child",
      "editor.Sprite2D",
      "color.r",
      0.5,
    );
    eq(
      h.toasts,
      [
        {
          message: "Set instance field failed: Error: override refused",
          severity: "error",
        },
      ],
      "setField: failed instance override toasts and skips the refresh",
    );
    check(h.refreshed === 0, "setField: failed override does not refresh");
  }

  // ── remove component / add component ──────────────────────────
  {
    const h = makeHarness();
    await h.controller.removeComponent("e1", "editor.Sprite2D");
    eq(
      h.intents,
      [
        {
          kind: "removeComponent",
          entityId: "e1",
          typeId: "editor.Sprite2D",
        },
      ],
      "removeComponent: intent carries entity + type",
    );
    eq(h.toasts, [], "removeComponent: confirmed removal stays silent");
  }
  {
    const h = makeHarness();
    await h.controller.addComponent("e1", "editor.Sprite2D");
    eq(
      h.intents,
      [
        {
          kind: "addComponent",
          entityId: "e1",
          typeId: "editor.Sprite2D",
          values: {},
        },
      ],
      "addComponent: default values stay empty (bridge materializes)",
    );
    const h2 = makeHarness();
    h2.setApplication(errorApp("export not available", true));
    await h2.controller.addComponent("e1", "editor.Sprite2D", { asset: "a" });
    eq(
      h2.toasts,
      [
        {
          message: "Add component unavailable: export not available",
          severity: "error",
        },
      ],
      "addComponent: missing binding stays the unavailable lane",
    );
  }

  // ── set-field on multiple ─────────────────────────────────────
  {
    const h = makeHarness();
    h.setEntities([
      {
        id: "e2",
        name: "B",
        components: [
          { type_id: "T", values: { translation: { x: 0 }, rotation: 0 } },
        ],
      },
      {
        id: "e1",
        name: "A",
        components: [
          { type_id: "T", values: { translation: { x: 1 }, rotation: 0 } },
        ],
      },
      {
        id: "e3",
        name: "C",
        components: [{ type_id: "T", values: { rotation: 0 } }],
      },
      { id: "e4", name: "D", components: [] },
    ]);
    await h.controller.setFieldOnMultiple(
      ["e1", "e2", "e3", "e4", "e1"],
      "T",
      "translation.x",
      9,
    );
    eq(
      h.intents,
      [
        {
          kind: "setFieldMultiple",
          entityIds: ["e2", "e1"],
          typeId: "T",
          fieldPath: "translation.x",
          value: 9,
        },
      ],
      "setFieldMultiple: destinations are document-ordered owners with the key",
    );
    eq(
      h.authorships,
      [
        {
          authorship: "user",
          timestamp: 4242,
          rationale: "Multi-edit T.translation.x on 2 entities",
        },
      ],
      "setFieldMultiple: rationale names type, field and owner count",
    );
  }
  {
    const h = makeHarness();
    await h.controller.setFieldOnMultiple([], "T", "rotation", 1);
    eq(h.intents, [], "setFieldMultiple: empty request dispatches nothing");
    eq(h.toasts, [], "setFieldMultiple: empty request toasts nothing");
    await h.controller.setFieldOnMultiple(
      ["e1"],
      "editor.Transform2D",
      "scale.x",
      2,
    );
    eq(
      h.toasts,
      [
        {
          message: "No selected entities own that component.",
          severity: "error",
        },
      ],
      "setFieldMultiple: no owner with the key refuses defensively",
    );
    eq(h.intents, [], "setFieldMultiple: refusal dispatches nothing");
  }

  // ── delete single (DeleteEntity wire via shared lane) ─────────
  {
    const h = makeHarness();
    await h.controller.deleteEntity("");
    eq(h.intents, [], "deleteEntity: empty id dispatches nothing");
    await h.controller.deleteEntity("e1");
    eq(
      h.intents,
      [{ kind: "delete", entityIds: ["e1"] }],
      "deleteEntity: single id keeps the delete intent (lane builds DeleteEntity)",
    );
    eq(
      h.authorships,
      [{ authorship: "keyboard", timestamp: 4242 }],
      "deleteEntity: keyboard authorship with the pinned clock",
    );
    check(
      h.cleared === 1,
      "deleteEntity: sole selected deleted clears selection",
    );
    eq(h.selectedSets, [], "deleteEntity: clear path writes no id set");
  }
  {
    const h = makeHarness();
    h.setCurrentIntent(intentSnapshot({ selectedIds: ["e1", "e2"] }));
    await h.controller.deleteEntity("e2");
    eq(
      h.selectedSets,
      [["e1"]],
      "deleteEntity: only the verified id leaves the current selection",
    );
    check(h.cleared === 0, "deleteEntity: surviving selection is not cleared");
  }
  {
    const h = makeHarness();
    h.setCurrentIntent(intentSnapshot({ selectedIds: ["e1", "e9"] }));
    await h.controller.deleteEntity("e1");
    eq(
      h.selectedSets,
      [["e9"]],
      "deleteEntity: a selection made during the flight survives",
    );
  }
  {
    const h = makeHarness();
    h.setApplication(errorApp("still there after delete"));
    await h.controller.deleteEntity("e1");
    eq(
      h.toasts,
      [
        {
          message: "Delete entity failed: still there after delete",
          severity: "error",
        },
      ],
      "deleteEntity: rejected delete toasts once (TASK-472)",
    );
    check(
      h.cleared === 0 && h.selectedSets.length === 0,
      "deleteEntity: rejected delete leaves the selection intact",
    );
  }
  {
    const h = makeHarness();
    h.setCurrentIntent(intentSnapshot({ documentGeneration: 4 }));
    await h.controller.deleteEntity("e1");
    check(
      h.cleared === 0 && h.selectedSets.length === 0,
      "deleteEntity: document switch during flight writes no selection",
    );
    eq(
      h.toasts,
      [],
      "deleteEntity: verified delete stays silent despite switch",
    );
  }

  // ── delete batch (Batch wire via shared lane) ─────────────────
  {
    const h = makeHarness();
    await h.controller.deleteEntities(new Set<string>());
    eq(h.intents, [], "deleteEntities: empty batch dispatches nothing");
    h.setCurrentIntent(intentSnapshot({ selectedIds: ["e1", "e2"] }));
    await h.controller.deleteEntities(["e1", "e2"]);
    eq(
      h.intents,
      [{ kind: "delete", entityIds: ["e1", "e2"] }],
      "deleteEntities: many ids keep one atomic delete intent (lane builds Batch)",
    );
    check(
      h.cleared === 1,
      "deleteEntities: all selected deleted clears selection",
    );
  }
  {
    const h = makeHarness();
    h.setApplication(errorApp("batch refused"));
    await h.controller.deleteEntities(new Set(["e1", "e2"]));
    eq(
      h.toasts,
      [
        {
          message: "Delete entities failed: batch refused",
          severity: "error",
        },
      ],
      "deleteEntities: rejected batch toasts once with the plural label",
    );
    check(
      h.cleared === 0 && h.selectedSets.length === 0,
      "deleteEntities: rejected batch leaves the selection intact",
    );
  }

  // ── create entity ─────────────────────────────────────────────
  {
    const h = makeHarness();
    h.setEntities([
      { id: "a", name: "Entity 2", components: [] },
      { id: "b", name: "Hero", components: [] },
      { id: "c", name: "Entity 10", components: [] },
    ]);
    await h.controller.createEntity();
    eq(
      h.intents,
      [
        {
          kind: "create",
          entityId: "ent_new",
          name: "Entity 11",
          components: [
            { type_id: "editor.Transform2D", values: {} },
            { type_id: "editor.Sprite2D", values: {} },
          ],
        },
      ],
      "createEntity: suffix scan + visible-starter template (TASK-358)",
    );
    eq(
      h.selectedEntity,
      ["ent_new"],
      "createEntity: verified create selects the new entity",
    );
    eq(
      h.focused,
      ["ent_new"],
      "createEntity: verified create focuses the new row",
    );
    eq(h.toasts, [], "createEntity: confirmed create stays silent");
  }
  {
    const h = makeHarness();
    h.setEntities([]);
    h.setCurrentIntent(intentSnapshot({ selectionGeneration: 6 }));
    await h.controller.createEntity();
    eq(
      h.intents,
      [
        {
          kind: "create",
          entityId: "ent_new",
          name: "Entity 1",
          components: [
            { type_id: "editor.Transform2D", values: {} },
            { type_id: "editor.Sprite2D", values: {} },
          ],
        },
      ],
      "createEntity: empty document starts at Entity 1",
    );
    eq(
      h.selectedEntity,
      [],
      "createEntity: intent moved during flight keeps the newer selection",
    );
    eq(
      h.focused,
      [],
      "createEntity: intent moved during flight requests no focus",
    );
  }
  {
    const h = makeHarness();
    h.setApplication(errorApp("create refused by core"));
    await h.controller.createEntity();
    eq(
      h.toasts,
      [
        {
          message: "Create entity failed: create refused by core",
          severity: "error",
        },
      ],
      "createEntity: rejected create toasts once (TASK-472)",
    );
    check(
      h.selectedEntity.length === 0 && h.focused.length === 0,
      "createEntity: rejected create never selects or focuses",
    );
    const h2 = makeHarness();
    h2.setApplication(noOpApp());
    await h2.controller.createEntity();
    eq(
      h2.selectedEntity,
      ["ent_new"],
      "createEntity: observed no-op creation still selects (GUI contract)",
    );
  }

  // ── bound logic (TASK-156) ────────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.openBoundLogic("e2");
    eq(
      h.events,
      ["openLogic", "markLogic", "enterLogic"],
      "openBoundLogic: bound graph opens + marks before the mode switch",
    );
    eq(h.logicOpened, ["logic/walk"], "openBoundLogic: opens the bound asset");
    eq(h.logicMarked, ["logic/walk"], "openBoundLogic: marks the pending open");
    check(h.logicEntered === 1, "openBoundLogic: lands in logic mode once");
    eq(h.toasts, [], "openBoundLogic: successful bound open stays silent");
  }
  {
    const h = makeHarness();
    await h.controller.openBoundLogic("e1");
    eq(
      h.events,
      ["enterLogic"],
      "openBoundLogic: no binding keeps the recipe picker destination",
    );
    const h2 = makeHarness();
    h2.setEntities([
      {
        id: "e7",
        name: "Prefixed",
        components: [
          { type_id: "LogicBindingWalk", values: { asset_id: "logic/run" } },
        ],
      },
      {
        id: "e8",
        name: "Empty",
        components: [
          { type_id: "editor.LogicBinding", values: { asset_id: "" } },
        ],
      },
      {
        id: "e9",
        name: "Numeric",
        components: [
          { type_id: "editor.LogicBinding", values: { asset_id: 7 } },
        ],
      },
    ]);
    await h2.controller.openBoundLogic("e7");
    eq(
      h2.logicOpened,
      ["logic/run"],
      "openBoundLogic: LogicBinding-prefixed type also resolves",
    );
    await h2.controller.openBoundLogic("e8");
    await h2.controller.openBoundLogic("e9");
    await h2.controller.openBoundLogic("missing");
    eq(
      h2.logicOpened,
      ["logic/run"],
      "openBoundLogic: empty/non-string asset_id and unknown entity open nothing",
    );
    check(
      h2.logicEntered === 4,
      "openBoundLogic: every path still enters logic mode exactly once",
    );
  }
  {
    const h = makeHarness();
    h.failLogicOpen(new Error("graph store closed"));
    await h.controller.openBoundLogic("e2");
    eq(
      h.toasts,
      [
        {
          message:
            'Could not open bound logic graph "logic/walk": graph store closed',
          severity: "error",
        },
      ],
      "openBoundLogic: failed load toasts the cause",
    );
    eq(
      h.logicMarked,
      [],
      "openBoundLogic: failed load never marks a pending open",
    );
    check(
      h.logicEntered === 1,
      "openBoundLogic: failed load still lands on the picker",
    );
  }

  console.log(
    `scene-entity-actions-controller proof: ${assertions} assertions PASS`,
  );
}

void main();
