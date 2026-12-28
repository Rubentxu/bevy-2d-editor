/**
 * Headless node proof for the asset-entity actions (TASK-737,
 * R26 b16; asset lane TASK-442/456). Bundled and run by the shared
 * TASK-403 Node runner, same harness as
 * `document-lifecycle-controller.test.ts`.
 *
 * Why this layer: the asset field/commit/add/remove-entity/save
 * handlers used to inline in `useSceneHandlers`; they now live in
 * `AssetEntityActionsController` — the exact object the hook
 * wires — so the verified-outcome contract (dispatch + re-read
 * verification, unavailable vs failed wording, spelled-out
 * starter template, save recovery toast) is proven here against
 * deferred fakes. Verification itself stays single-sourced in
 * `scene-state-controller.ts` (`verifyComponentInDocument`).
 *
 * Scenarios:
 * - commit wraps the field path as [fieldPath]; remove-component
 *   propagates dispatch failures (no catch, as before)
 * - add-component: verified success silent; missing component
 *   toasts the verifier cause; dispatch throw splits
 *   unavailable/failed; unreadable re-read toasts the verify cause
 * - add-entity: suffix scan (unreadable doc falls back to
 *   Entity 1), spelled-out defaults, verified local_id returned;
 *   dispatch/verify failures return null with one toast
 * - remove-entity failure toasts; undo/redo pass through; save
 *   distinguishes AssetNotOpen recovery from plain failure
 */

import {
  AssetEntityActionsController,
  type AssetEntityActionsDeps,
} from "./asset-entity-actions-controller";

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

function assetDoc(entities: unknown): string {
  return JSON.stringify({ entities });
}

interface Harness {
  controller: AssetEntityActionsController;
  commands: unknown[];
  toasts: Toast[];
  undone: number;
  redone: number;
  saved: number;
  setDispatch: (fn: (command: object) => Promise<string | void>) => void;
  setDocReads: (reads: Array<string | Error>) => void;
  setSaveBehavior: (fn: () => Promise<void>) => void;
}

function makeHarness(tweak: Partial<AssetEntityActionsDeps> = {}): Harness {
  const commands: unknown[] = [];
  const toasts: Toast[] = [];
  let dispatchImpl: (command: object) => Promise<string | void> = async () =>
    undefined;
  let reads: Array<string | Error> = [];
  let saveImpl: () => Promise<void> = async () => undefined;
  let undone = 0;
  let redone = 0;
  let saved = 0;
  const deps: AssetEntityActionsDeps = {
    dispatchAsset: async (command) => {
      commands.push(command);
      return dispatchImpl(command);
    },
    undoAsset: async () => {
      undone += 1;
    },
    redoAsset: async () => {
      redone += 1;
    },
    saveAsset: async () => {
      saved += 1;
      await saveImpl();
    },
    getAssetDocumentJson: async () => {
      const next = reads.shift();
      if (next instanceof Error) throw next;
      return next ?? assetDoc([]);
    },
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    makeEntityId: () => "ent_asset1",
    ...tweak,
  };
  return {
    controller: new AssetEntityActionsController(deps),
    commands,
    toasts,
    get undone() {
      return undone;
    },
    get redone() {
      return redone;
    },
    get saved() {
      return saved;
    },
    setDispatch: (fn) => {
      dispatchImpl = fn;
    },
    setDocReads: (next) => {
      reads = [...next];
    },
    setSaveBehavior: (fn) => {
      saveImpl = fn;
    },
  };
}

async function main(): Promise<void> {
  // ── commit / remove-component ─────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.commit("loc1", "editor.Transform2D", "translation.x", 4);
    eq(
      h.commands,
      [
        {
          type: "SetComponentValue",
          local_id: "loc1",
          type_id: "editor.Transform2D",
          field_path: ["translation.x"],
          value: 4,
        },
      ],
      "commit: C-2 adapter wraps fieldPath as [fieldPath]",
    );
    eq(h.toasts, [], "commit: resolved dispatch stays silent");
  }
  {
    const h = makeHarness();
    await h.controller.removeComponent("loc1", "editor.Sprite2D");
    eq(
      h.commands,
      [
        {
          type: "RemoveComponent",
          local_id: "loc1",
          type_id: "editor.Sprite2D",
        },
      ],
      "removeComponent: command carries local_id + type_id",
    );
    const h2 = makeHarness();
    h2.setDispatch(async () => {
      throw new Error("dispatch exploded");
    });
    let propagated: unknown = null;
    try {
      await h2.controller.removeComponent("loc1", "editor.Sprite2D");
    } catch (e) {
      propagated = e instanceof Error ? e.message : String(e);
    }
    check(
      propagated === "dispatch exploded",
      "removeComponent: dispatch failure propagates (no catch, as before)",
    );
    eq(
      h2.toasts,
      [],
      "removeComponent: propagated failure toasts nothing here",
    );
  }

  // ── add-component verified lane ───────────────────────────────
  {
    const h = makeHarness();
    h.setDocReads([
      assetDoc([
        {
          local_id: "loc1",
          components: [{ type_id: "editor.Sprite2D", values: {} }],
        },
      ]),
    ]);
    await h.controller.addComponent("loc1", "editor.Sprite2D");
    eq(
      h.commands,
      [
        {
          type: "AddComponent",
          local_id: "loc1",
          type_id: "editor.Sprite2D",
          values: {},
        },
      ],
      "addComponent: dispatches AddComponent with empty values",
    );
    eq(h.toasts, [], "addComponent: verified add stays silent");
  }
  {
    const h = makeHarness();
    h.setDocReads([assetDoc([{ local_id: "loc1", components: [] }])]);
    await h.controller.addComponent("loc1", "editor.Sprite2D");
    eq(
      h.toasts,
      [
        {
          message:
            'Add component failed: component "editor.Sprite2D" is not present on entity "loc1" in the returned document',
          severity: "error",
        },
      ],
      "addComponent: unverified add toasts the verifier cause",
    );
  }
  {
    const h = makeHarness();
    h.setDispatch(async () => {
      throw new Error("core rejected the add");
    });
    await h.controller.addComponent("loc1", "editor.Sprite2D");
    eq(
      h.toasts,
      [
        {
          message: "Add component failed: core rejected the add",
          severity: "error",
        },
      ],
      "addComponent: thrown dispatch surfaces its cause, never escapes",
    );
    const h2 = makeHarness();
    h2.setDispatch(async () => {
      throw new Error(
        "bridge binding dispatch unavailable: export not available",
      );
    });
    await h2.controller.addComponent("loc1", "editor.Sprite2D");
    check(
      h2.toasts.length === 1 &&
        h2.toasts[0].message ===
          "Add component unavailable: bridge binding dispatch unavailable: export not available" &&
        h2.toasts[0].severity === "error",
      "addComponent: missing binding uses the unavailable wording",
    );
  }
  {
    const h = makeHarness();
    h.setDocReads([new Error("document read failed")]);
    await h.controller.addComponent("loc1", "editor.Sprite2D");
    eq(
      h.toasts,
      [
        {
          message:
            "Add component failed: could not verify the asset document after dispatch: document read failed",
          severity: "error",
        },
      ],
      "addComponent: unreadable re-read toasts the verify cause",
    );
  }

  // ── add-entity (TASK-456) ─────────────────────────────────────
  {
    const h = makeHarness();
    h.setDocReads([
      assetDoc([{ name: "Entity 3" }, { name: "Hero" }]),
      assetDoc([{ local_id: "ent_asset1" }]),
    ]);
    const id = await h.controller.addEntity();
    check(
      id === "ent_asset1",
      "addEntity: verified creation returns the local_id",
    );
    eq(
      h.commands,
      [
        {
          type: "AddEntity",
          local_id: "ent_asset1",
          name: "Entity 4",
          local_path: "/Entity_4",
          components: [
            {
              type_id: "editor.Transform2D",
              values: {
                translation: { x: 0, y: 0 },
                rotation: 0,
                scale: { x: 1, y: 1 },
              },
            },
            {
              type_id: "editor.Sprite2D",
              values: {
                asset: "",
                color: { r: 1, g: 1, b: 1, a: 1 },
                anchor: "Center",
              },
            },
          ],
        },
      ],
      "addEntity: suffix scan + spelled-out builtin defaults (asset processor)",
    );
    eq(h.toasts, [], "addEntity: verified creation stays silent");
  }
  {
    const h = makeHarness();
    h.setDocReads([
      new Error("no document yet"),
      assetDoc([{ local_id: "ent_asset1" }]),
    ]);
    const id = await h.controller.addEntity();
    check(id === "ent_asset1", "addEntity: unreadable scan doc still creates");
    const command = h.commands[0] as { name: string };
    check(
      command.name === "Entity 1",
      "addEntity: unreadable scan falls back to Entity 1",
    );
  }
  {
    const h = makeHarness();
    h.setDispatch(async () => {
      throw new Error("asset slot closed");
    });
    const id = await h.controller.addEntity();
    check(id === null, "addEntity: dispatch failure returns null");
    eq(
      h.toasts,
      [{ message: "Add entity failed: asset slot closed", severity: "error" }],
      "addEntity: dispatch failure toasts once",
    );
    const h2 = makeHarness();
    h2.setDispatch(async () => {
      throw new Error("export not available");
    });
    check(
      (await h2.controller.addEntity()) === null &&
        h2.toasts[0].message === "Add entity unavailable: export not available",
      "addEntity: missing binding uses the unavailable wording and returns null",
    );
  }
  {
    const h = makeHarness();
    h.setDocReads([assetDoc([]), assetDoc([{ local_id: "someone-else" }])]);
    const id = await h.controller.addEntity();
    check(id === null, "addEntity: unverified creation returns null");
    eq(
      h.toasts,
      [
        {
          message:
            "Add entity failed: the asset document does not contain the new entity after dispatch.",
          severity: "error",
        },
      ],
      "addEntity: unverified creation names the missing entity",
    );
    const h2 = makeHarness();
    h2.setDocReads([assetDoc([]), new Error("verify read died")]);
    check(
      (await h2.controller.addEntity()) === null &&
        h2.toasts[0].message ===
          "Add entity failed: could not verify the asset document after dispatch: verify read died",
      "addEntity: unreadable verify read returns null with the verify cause",
    );
  }

  // ── remove-entity / undo / redo ───────────────────────────────
  {
    const h = makeHarness();
    await h.controller.removeEntity("loc9");
    eq(
      h.commands,
      [{ type: "RemoveEntity", local_id: "loc9" }],
      "removeEntity: command carries the local_id",
    );
    eq(h.toasts, [], "removeEntity: resolved dispatch stays silent");
    const h2 = makeHarness();
    h2.setDispatch(async () => {
      throw new Error("entity locked");
    });
    await h2.controller.removeEntity("loc9");
    eq(
      h2.toasts,
      [{ message: "Remove entity failed: entity locked", severity: "error" }],
      "removeEntity: thrown dispatch toasts its cause",
    );
  }
  {
    const h = makeHarness();
    await h.controller.undo();
    await h.controller.redo();
    check(
      h.undone === 1 && h.redone === 1,
      "undo/redo: asset history passes through exactly once each",
    );
  }

  // ── save (TASK-74 recovery) ───────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.save();
    check(h.saved === 1, "save: resolved save calls through once");
    eq(h.toasts, [], "save: successful save stays silent");
  }
  {
    const h = makeHarness();
    const notOpen = new Error("backend slot empty");
    notOpen.name = "AssetNotOpenError";
    h.setSaveBehavior(async () => {
      throw notOpen;
    });
    await h.controller.save();
    eq(
      h.toasts,
      [
        {
          message:
            "Save failed: backend slot empty — open a Scene Asset from the Project Browser, or use Back to Scene to return to the scene.",
          severity: "error",
        },
      ],
      "save: AssetNotOpenError names the recovery path (TASK-74)",
    );
    const h2 = makeHarness();
    h2.setSaveBehavior(async () => {
      throw new Error("No asset open right now");
    });
    await h2.controller.save();
    check(
      h2.toasts[0].message.includes(
        "open a Scene Asset from the Project Browser",
      ),
      "save: message-matched absence also takes the recovery wording",
    );
    const h3 = makeHarness();
    h3.setSaveBehavior(async () => {
      throw new Error("disk full");
    });
    await h3.controller.save();
    eq(
      h3.toasts,
      [{ message: "Save failed: disk full", severity: "error" }],
      "save: ordinary failure keeps the plain wording",
    );
    const h4 = makeHarness();
    h4.setSaveBehavior(async () => {
      // eslint-disable-next-line no-throw-literal
      throw "weird string failure";
    });
    await h4.controller.save();
    eq(
      h4.toasts,
      [{ message: "Save failed: weird string failure", severity: "error" }],
      "save: non-Error failure stringifies into the plain wording",
    );
  }

  console.log(
    `asset-entity-actions-controller proof: ${assertions} assertions PASS`,
  );
}

void main();
