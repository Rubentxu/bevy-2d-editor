/**
 * Scene-asset entity use cases extracted from `useSceneHandlers`
 * (TASK-737, R26 b16; asset lane TASK-442/456).
 *
 * Field commits, add/remove component, add/remove entity and the
 * asset undo/redo/save used to inline in the root hook between the
 * mode switches and the canvas handlers. They now live here whole
 * — dispatched over the asset document lane and verified against
 * the re-read asset document before any success is reported —
 * and the hook only composes them. This lane is deliberately
 * separate from `SceneEntityActionsController`: the asset
 * processor materializes only user-registry schemas (plus the
 * Sprite2D material keys), so its starter template spells the
 * builtin defaults out, and verification reads the asset document
 * (`verifyComponentInDocument`) instead of the shared scene lane
 * (TASK-729). No shared-lane duplication: the scene controller
 * owns scene presentation; this controller owns the asset one.
 *
 * Headless by design (same harness as
 * `document-lifecycle-controller.test.ts`): every seam is an
 * injected dep, so `asset-entity-actions-controller.test.ts`
 * proves the exact object the hook wires against deferred fakes.
 */
import { isExportUnavailableError } from "../services/EditorGateway";
import { verifyComponentInDocument } from "./scene-state-controller";
import type { ToastSeverity } from "./useToasts";

export interface AssetEntityActionsDeps {
  /** Asset-document command dispatch (`AssetCommand` envelopes). */
  dispatchAsset: (command: object) => Promise<string | void>;
  undoAsset: () => Promise<void>;
  redoAsset: () => Promise<void>;
  saveAsset: () => Promise<void>;
  /** Current asset document as JSON (suffix scan + verification). */
  getAssetDocumentJson: () => Promise<string>;
  addToast: (message: string, severity?: ToastSeverity) => unknown;
  /** Fresh local id for an added entity (hook supplies template). */
  makeEntityId: () => string;
}

/**
 * Asset-document entity actions for the GUI. Stateless: every
 * method reads fresh state through its deps. Bodies are the
 * pre-extraction hook handlers verbatim, with `assets.*` reads
 * routed through the deps.
 */
export class AssetEntityActionsController {
  private readonly deps: AssetEntityActionsDeps;

  constructor(deps: AssetEntityActionsDeps) {
    this.deps = deps;
  }

  // C-2 adapter wraps fieldPath as [fieldPath].
  commit = async (
    localId: string,
    typeId: string,
    fieldPath: string,
    value: unknown,
  ): Promise<void> => {
    const command = {
      type: "SetComponentValue",
      local_id: localId,
      type_id: typeId,
      field_path: [fieldPath],
      value,
    };
    await this.deps.dispatchAsset(command);
  };

  addComponent = async (localId: string, typeId: string): Promise<void> => {
    const { dispatchAsset, getAssetDocumentJson, addToast } = this.deps;
    const command = {
      type: "AddComponent",
      local_id: localId,
      type_id: typeId,
      values: {},
    };
    // TASK-442: same verified-outcome contract as the scene
    // lane. A thrown dispatch (missing binding or core
    // rejection) surfaces its cause instead of escaping as an
    // unhandled rejection that looks like success; a resolved
    // dispatch is verified against the re-read asset document
    // (entity by `local_id` + component + materialized values).
    try {
      await dispatchAsset(command);
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        isExportUnavailableError(cause)
          ? `Add component unavailable: ${cause}`
          : `Add component failed: ${cause}`,
        "error",
      );
      return;
    }
    try {
      const doc: unknown = JSON.parse(await getAssetDocumentJson());
      const outcome = verifyComponentInDocument(doc, localId, typeId, {
        idKey: "local_id",
      });
      if (!outcome.ok) {
        addToast(`Add component failed: ${outcome.cause}`, "error");
      }
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        `Add component failed: could not verify the asset document after dispatch: ${cause}`,
        "error",
      );
    }
  };

  removeComponent = async (localId: string, typeId: string): Promise<void> => {
    const command = {
      type: "RemoveComponent",
      local_id: localId,
      type_id: typeId,
    };
    await this.deps.dispatchAsset(command);
  };

  // TASK-456: scene-parity entity creation for Scene Assets. Same
  // starter template and verified-outcome contract as the scene
  // lane (create-entity / TASK-442): dispatch AddEntity, then
  // verify against the re-read asset document before reporting the
  // new local_id to the caller.
  addEntity = async (): Promise<string | null> => {
    const { dispatchAsset, getAssetDocumentJson, addToast, makeEntityId } =
      this.deps;
    // Name suffix scan mirrors scene create; the document is
    // read through the same bridge the verify step below uses
    // (the assets API does not carry the live document).
    let maxSuffix = 0;
    const re = /^Entity (\d+)$/;
    try {
      const current = JSON.parse(await getAssetDocumentJson()) as {
        entities?: Array<{ name: string }>;
      };
      for (const e of current.entities ?? []) {
        const m = re.exec(e.name);
        if (m) {
          const n = parseInt(m[1], 10);
          if (!Number.isNaN(n) && n > maxSuffix) maxSuffix = n;
        }
      }
    } catch {
      // No readable document: the dispatch below surfaces the cause.
    }
    const newName = `Entity ${maxSuffix + 1}`;
    const localId = makeEntityId();
    // TASK-456: same end-state template as scene create, but
    // with the builtin defaults spelled out. The scene bridge
    // materializes them from the builtin registry; the asset
    // processor only materializes user-registry schemas (plus the
    // Sprite2D material keys), so {} would leave Transform2D/Sprite2D
    // field-less in the re-read document (probe-verified).
    const command = {
      type: "AddEntity",
      local_id: localId,
      name: newName,
      local_path: `/${newName.replace(/\s+/g, "_")}`,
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
    };
    try {
      await dispatchAsset(command);
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        isExportUnavailableError(cause)
          ? `Add entity unavailable: ${cause}`
          : `Add entity failed: ${cause}`,
        "error",
      );
      return null;
    }
    try {
      const doc = JSON.parse(await getAssetDocumentJson()) as {
        entities?: Array<{ local_id: string }>;
      };
      if (!doc.entities?.some((e) => e.local_id === localId)) {
        addToast(
          "Add entity failed: the asset document does not contain the new entity after dispatch.",
          "error",
        );
        return null;
      }
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        `Add entity failed: could not verify the asset document after dispatch: ${cause}`,
        "error",
      );
      return null;
    }
    return localId;
  };

  removeEntity = async (localId: string): Promise<void> => {
    const { dispatchAsset, addToast } = this.deps;
    const command = {
      type: "RemoveEntity",
      local_id: localId,
    };
    try {
      await dispatchAsset(command);
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(`Remove entity failed: ${cause}`, "error");
    }
  };

  undo = async (): Promise<void> => {
    await this.deps.undoAsset();
  };

  redo = async (): Promise<void> => {
    await this.deps.redoAsset();
  };

  save = async (): Promise<void> => {
    const { saveAsset, addToast } = this.deps;
    try {
      await saveAsset();
    } catch (e) {
      // TASK-74 (AC2): a failed asset save (e.g. "No asset open" ->
      // AssetNotOpenError when the backend slot is empty) must show
      // in the UI with a recovery path, not escape as an unhandled
      // pageerror. The recovery is the visible Back action plus
      // reopening an asset from the Project Browser.
      const message = e instanceof Error ? e.message : String(e);
      const noAssetOpen =
        (e instanceof Error && e.name === "AssetNotOpenError") ||
        message.includes("No asset open");
      addToast(
        noAssetOpen
          ? `Save failed: ${message} — open a Scene Asset from the Project Browser, or use Back to Scene to return to the scene.`
          : `Save failed: ${message}`,
        "error",
      );
    }
  };
}
