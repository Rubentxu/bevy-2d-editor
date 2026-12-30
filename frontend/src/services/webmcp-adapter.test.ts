/**
 * Headless node proof for the WebMCP graphic-session adapter
 * (TASK-180, evolved by TASK-196 to catalog-derived tools).
 * No browser, no dev server, no Playwright.
 *
 * What is real here: the adapter (`webmcp-adapter.ts`), the
 * generated catalog (`webmcp-catalog.ts`, checked against the
 * committed `crates/editor-protocol/capabilities.json` golden by
 * recomputing the TASK-196 derivation), and the `EditorGateway`
 * dispatcher (`createEditorGateway`) — mutations go through the
 * exact code path the GUI uses. It also checks the TASK-331
 * TS↔Rust wire-contract golden (`crates/editor-protocol/
 * wire-contract.json`, generated from Rust — never hand-written
 * here): scene snapshot, pending changeset and typed error
 * shapes must match what this suite's fake bridge and the bridge
 * typed-error parser (`typed-wasm-error.ts`, TASK-623 — formerly
 * the SDK error mapper) expect, so a Rust wire change that regenerates
 * the golden breaks this proof until TS catches up. What is
 * simulated, and declared as such:
 *   - the WebMCP client: a fake `modelContext` with Chromium 151
 *     semantics (probe TASK-196: `registerTool(tool, {signal})`
 *     returning a promise, duplicate names throw, aborting the
 *     signal unregisters). Real-browser discovery/invocation is
 *     proven separately by `tests/webmcp-real-session.spec.ts`
 *     (Playwright + CDP `WebMCP.invokeTool`); this node proof is
 *     the regression suite, not the real-browser evidence.
 *   - the WASM session store behind the bridge: an in-memory fake
 *     implementing the `dispatch_command` / `get_scene_snapshot` /
 *     `undo` / `list_schemas` bridge seam with Rust-like semantics
 *     (apply + inverse on a shared operation log).
 *
 * Run (from the repo root; compiles only this module graph to a
 * temp CJS dir, writes nothing into the repo):
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc \
 *     frontend/src/services/webmcp-adapter.test.ts \
 *     --outDir "$OUT" --module commonjs --target es2022 \
 *     --moduleResolution node10 --strict --skipLibCheck --esModuleInterop
 *   node "$OUT/services/webmcp-adapter.test.js"
 * The quick gate's `frontend-node-tests` stage
 * (pipelines/ci/quick.pipeline.kts) compiles and runs this proof
 * together with useDockPrefs.migration.test.ts and fails on any
 * assertion.
 */

import {
  createEditorGateway,
  type DispatchResult,
  type SceneObservation,
  type WindowWithBridge,
} from "./EditorGateway";
import {
  createWebMcpAdapter,
  detectModelContext,
  type ModelContextLike,
  type WebMcpGatewayLike,
  type WebMcpRegisterOptions,
  type WebMcpToolDescriptor,
} from "./webmcp-adapter";
import { WEBMCP_CATALOG } from "./webmcp-catalog";
import {
  createWebMcpBuildSession,
  type WebMcpHostBuildExecutor,
  type WebMcpHostBuildRequest,
} from "./webmcp-build";
import type {
  WebMcpRuntimeDispatchResult,
  WebMcpRuntimeHostExecutor,
} from "./webmcp-runtime-host";
import {
  buildBuildExportPackage,
  planBuildExport,
  type BuildExportPackage,
  type BuildExportSource,
} from "./build-export-handoff";
import { sha256Hex } from "./project-backup";
import { parseTypedWasmError } from "./typed-wasm-error";

// ── tiny assertion helpers (no test framework in this repo; the quick
// gate's frontend-node-tests stage compiles+runs this file) ──────────────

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
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

/** Key-order-insensitive rendering for golden (Rust serde) compares. */
function canonical(value: unknown): string {
  if (Array.isArray(value)) {
    return `[${value.map(canonical).join(",")}]`;
  }
  if (typeof value === "object" && value !== null) {
    const entries = Object.keys(value)
      .sort()
      .map(
        (key) =>
          `${JSON.stringify(key)}:${canonical(
            (value as Record<string, unknown>)[key],
          )}`,
      );
    return `{${entries.join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

// ── fake modelContext: Chromium-151-shaped simulated WebMCP client ────────

class FakeModelContext implements ModelContextLike {
  readonly tools = new Map<string, WebMcpToolDescriptor>();
  registerCalls = 0;

  registerTool = (
    tool: WebMcpToolDescriptor,
    options?: WebMcpRegisterOptions,
  ): Promise<void> => {
    this.registerCalls += 1;
    if (this.tools.has(tool.name)) {
      throw new Error(`Duplicate tool name: ${tool.name}`);
    }
    if (typeof tool.execute !== "function") {
      throw new Error(`tool ${tool.name} has no execute`);
    }
    this.tools.set(tool.name, tool);
    options?.signal?.addEventListener(
      "abort",
      () => {
        this.tools.delete(tool.name);
      },
      { once: true },
    );
    return Promise.resolve(undefined);
  };

  async executeTool(
    name: string,
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const tool = this.tools.get(name);
    if (!tool) throw new Error(`tool not registered: ${name}`);
    const result = await tool.execute(args);
    const text = result.content
      .filter((part) => part.type === "text")
      .map((part) => part.text)
      .join("");
    return JSON.parse(text) as Record<string, unknown>;
  }
}

// ── fake session bridge: in-memory store behind the real gateway ──────────

interface FakeComponent {
  type_id: string;
  values: Record<string, unknown>;
}

interface FakeEntity {
  id: string;
  name: string;
  parent?: string;
  components: FakeComponent[];
}

type UndoFn = () => void;

// TASK-794: in-memory rig studio state mirroring the Rust
// `RigStudioState` agency shape (v2 registries) used by the fake
// bridge's `get_rig_studio` / `rig_studio_*` exports.
interface FakeRigBone {
  id: string;
  name: string;
}

interface FakeRigKey {
  time_ms: number;
  rotation_rad: number;
}

interface FakeRigTrack {
  bone: string;
  rotation: FakeRigKey[];
}

interface FakeRigClip {
  name: string;
  duration_ms: number;
  tracks: FakeRigTrack[];
}

interface FakeRigOverride {
  rotation_rad?: number;
}

interface FakeRigInstance {
  id: string;
  definition_id: string;
  active_skin: string;
  pose: { name: string; overrides: Record<string, FakeRigOverride> };
  clips: FakeRigClip[];
  active_clip: string | null;
}

interface FakeRigDefinition {
  id: string;
  skeleton: { bones: FakeRigBone[] };
  slot_rig: { skins: Array<{ id: string }> };
}

interface FakeRigState {
  format_version: number;
  skeleton: { bones: FakeRigBone[] };
  slot_rig: { skins: Array<{ id: string }> };
  active_skin: string;
  pose: { name: string; overrides: Record<string, FakeRigOverride> };
  clips: FakeRigClip[];
  active_clip: string | null;
  definitions: FakeRigDefinition[];
  instances: FakeRigInstance[];
  selected_instance: string | null;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function makeFakeBridge() {
  const doc = {
    version: "1",
    scene_id: "scene-1",
    name: "Main",
    entities: [
      {
        id: "e1",
        name: "Player",
        components: [
          { type_id: "Transform2D", values: { translation: { x: 0, y: 0 } } },
        ],
      },
      {
        id: "e2",
        name: "Enemy",
        components: [
          { type_id: "Transform2D", values: { translation: { x: 5, y: 5 } } },
        ],
      },
    ] as FakeEntity[],
  };
  // TASK-509: entries carry BOTH directions and a cursor, like
  // the Rust operation log — undo/redo envelopes report the log
  // state the operation itself produced.
  const log: Array<{ undo: UndoFn; redo: UndoFn }> = [];
  let cursor = -1;
  let revisionCounter = 0;
  let dispatchCalls = 0;

  const findEntity = (id: string): FakeEntity => {
    const entity = doc.entities.find((candidate) => candidate.id === id);
    if (!entity) throw `Entity not found: ${id}`;
    return entity;
  };

  const findComponent = (entity: FakeEntity, typeId: string): FakeComponent => {
    const component = entity.components.find(
      (candidate) => candidate.type_id === typeId,
    );
    if (!component) throw `ComponentNotFound: ${typeId}`;
    return component;
  };

  const setDotted = (
    values: Record<string, unknown>,
    path: string,
    value: unknown,
  ): unknown => {
    const parts = path.split(".");
    let cursor: Record<string, unknown> = values;
    for (const part of parts.slice(0, -1)) {
      cursor = cursor[part] as Record<string, unknown>;
    }
    const last = parts[parts.length - 1];
    const previous = cursor[last];
    cursor[last] = value;
    return previous;
  };

  // ── TASK-794 fake rig bridge (Rust-mirroring semantics) ──────────
  // Content-addressed revision (equal state -> equal revision),
  // revision CAS before any edit, typed `{ok:false,error}`
  // rejections that leave the state untouched and delta replies
  // identical in shape to `wasm_rig_studio`.
  let rigState: FakeRigState | null = null;
  let rigRevision: string | null = null;

  const fakeRigRevision = (state: FakeRigState | null): string | null => {
    if (!state) return null;
    const text = JSON.stringify(state);
    let hash = 0x811c9dc5;
    for (let i = 0; i < text.length; i += 1) {
      hash ^= text.charCodeAt(i);
      hash = Math.imul(hash, 0x01000193) >>> 0;
    }
    return `fake-rig-${hash.toString(16).padStart(8, "0")}-${text.length}`;
  };

  const rigError = (
    code: string,
    message: string,
    extra: Record<string, unknown> = {},
  ): string =>
    JSON.stringify({ ok: false, error: { code, message, ...extra } });

  const rigConflict = (
    expectedRevision: string | null | undefined,
  ): string | null => {
    if (expectedRevision === null || expectedRevision === undefined) {
      return null;
    }
    const expectedNorm = expectedRevision === "" ? null : expectedRevision;
    if (expectedNorm !== rigRevision) {
      return rigError(
        "revision_conflict",
        `rig state revision conflict: expected ${expectedRevision}, actual ${rigRevision ?? "<absent>"}; refusing to overwrite`,
        {
          expected_revision: expectedRevision,
          actual_revision: rigRevision,
        },
      );
    }
    return null;
  };

  const rigChangedSections = (
    before: FakeRigState,
    after: FakeRigState,
  ): string[] => {
    const changed: string[] = [];
    const beforeSelected = before.instances.find(
      (instance) => instance.id === before.selected_instance,
    );
    const afterSelected = after.instances.find(
      (instance) => instance.id === after.selected_instance,
    );
    if (
      JSON.stringify(beforeSelected?.pose ?? null) !==
      JSON.stringify(afterSelected?.pose ?? null)
    ) {
      changed.push("pose");
    }
    if (
      JSON.stringify(beforeSelected?.clips ?? null) !==
      JSON.stringify(afterSelected?.clips ?? null)
    ) {
      changed.push("clips");
    }
    if (before.active_clip !== after.active_clip) changed.push("active_clip");
    if (
      JSON.stringify(before.definitions) !== JSON.stringify(after.definitions)
    ) {
      changed.push("definitions");
    }
    if (JSON.stringify(before.instances) !== JSON.stringify(after.instances)) {
      changed.push("instances");
    }
    if (before.selected_instance !== after.selected_instance) {
      changed.push("selected_instance");
    }
    return changed;
  };

  const rigFk = (state: FakeRigState, definitionId: string) => {
    const definition = state.definitions.find(
      (candidate) => candidate.id === definitionId,
    );
    return {
      bones: (definition?.skeleton.bones ?? []).map((bone) => ({
        id: bone.id,
        name: bone.name,
        x: 0,
        y: 0,
      })),
    };
  };

  const rigCommit = (
    next: FakeRigState,
    beforeRevision: string | null,
    includeSnapshot: boolean,
    fk: Record<string, unknown>,
  ): string => {
    const afterRevision = fakeRigRevision(next);
    const changed = rigChangedSections(rigState as FakeRigState, next);
    const payload: Record<string, unknown> = {
      ok: true,
      fk,
      revision: afterRevision,
      delta: {
        before_revision: beforeRevision,
        after_revision: afterRevision,
        changed,
      },
      response_mode: includeSnapshot ? "snapshot" : "delta",
    };
    if (includeSnapshot) payload.state = clone(next);
    return JSON.stringify(payload);
  };

  const getRigStudio = (): string =>
    JSON.stringify({
      ok: true,
      state: rigState ? clone(rigState) : null,
      revision: rigRevision,
    });

  const rigSetInstanceBoneRotation = (
    instanceId: string,
    bone: string,
    rotationRad: number,
    snapRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ): string => {
    const conflict = rigConflict(expectedRevision);
    if (conflict) return conflict;
    if (!Number.isFinite(rotationRad) || !Number.isFinite(snapRad)) {
      return rigError(
        "invalid_input",
        `invalid rig service input: value must be finite (got ${Number.isFinite(rotationRad) ? snapRad : rotationRad})`,
      );
    }
    if (!rigState) {
      return rigError(
        "no_rig_state",
        "no rig studio state in the active scene",
      );
    }
    const next = clone(rigState);
    const instance = next.instances.find(
      (candidate) => candidate.id === instanceId,
    );
    if (!instance) {
      return rigError(
        "unknown_instance",
        `unknown rig instance '${instanceId}'`,
        { instance: instanceId },
      );
    }
    const definition = next.definitions.find(
      (candidate) => candidate.id === instance.definition_id,
    );
    if (
      !definition ||
      !definition.skeleton.bones.some((candidate) => candidate.id === bone)
    ) {
      return rigError("invalid_input", `unknown bone '${bone}'`);
    }
    const snapped =
      snapRad > 0 ? Math.round(rotationRad / snapRad) * snapRad : rotationRad;
    const override = instance.pose.overrides[bone] ?? {};
    override.rotation_rad = snapped;
    instance.pose.overrides[bone] = override;
    // refresh_compat_view: flat view mirrors the selected instance.
    const selected = next.instances.find(
      (candidate) => candidate.id === next.selected_instance,
    );
    if (selected) {
      next.pose = clone(selected.pose);
      next.clips = clone(selected.clips);
      next.active_clip = selected.active_clip;
      next.active_skin = selected.active_skin;
    }
    const beforeRevision = rigRevision;
    const committed = rigCommit(
      next,
      beforeRevision,
      includeSnapshot ?? false,
      rigFk(next, instance.definition_id),
    );
    rigState = next;
    rigRevision = fakeRigRevision(next);
    return committed;
  };

  const rigEditKey = (
    clipName: string,
    bone: string,
    keyIndex: number,
    rotationRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ): string => {
    const conflict = rigConflict(expectedRevision);
    if (conflict) return conflict;
    if (!Number.isFinite(rotationRad)) {
      return rigError("invalid_input", "rotation key value must be finite");
    }
    if (!rigState) {
      return rigError(
        "no_rig_state",
        "no rig studio state in the active scene",
      );
    }
    const next = clone(rigState);
    const selectedId = next.selected_instance;
    const instance = next.instances.find(
      (candidate) => candidate.id === selectedId,
    );
    if (!instance) {
      return rigError(
        "unknown_instance",
        `unknown rig instance '${selectedId ?? ""}'`,
        { instance: selectedId ?? "" },
      );
    }
    const clip = instance.clips.find(
      (candidate) => candidate.name === clipName,
    );
    if (!clip) {
      return rigError("invalid_input", `unknown bone clip '${clipName}'`);
    }
    const track = clip.tracks.find((candidate) => candidate.bone === bone);
    if (!track) {
      return rigError(
        "invalid_input",
        `clip '${clipName}' has no track for bone '${bone}'`,
      );
    }
    const key = track.rotation[keyIndex];
    if (!key) {
      return rigError(
        "invalid_input",
        `clip '${clipName}' bone '${bone}' has no rotation key ${keyIndex}`,
      );
    }
    key.rotation_rad = rotationRad;
    next.clips = clone(instance.clips);
    const beforeRevision = rigRevision;
    const committed = rigCommit(
      next,
      beforeRevision,
      includeSnapshot ?? false,
      rigFk(next, instance.definition_id),
    );
    rigState = next;
    rigRevision = fakeRigRevision(next);
    return committed;
  };

  const bridge: WindowWithBridge = {
    get_scene_snapshot: () => JSON.stringify(doc),
    get_scene_revision: () => `${revisionCounter}:${doc.scene_id}`,
    get_rig_studio: () => getRigStudio(),
    rig_studio_set_instance_bone_rotation: rigSetInstanceBoneRotation,
    rig_studio_edit_key: rigEditKey,
    list_schemas: () =>
      JSON.stringify([
        { type_id: "Transform2D", fields: [] },
        { type_id: "Sprite2D", fields: [] },
      ]),
    // TASK-810: canonical templates as the Rust export returns them
    // (composition + schema defaults resolved in the engine).
    entity_create_templates: () =>
      JSON.stringify([
        {
          id: "empty",
          description: "Entity with no components",
          components: [],
        },
        {
          id: "visible",
          description: "Starter entity with Transform2D and Sprite2D",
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
                material_preset: "None",
              },
            },
          ],
        },
      ]),
    dispatch_command: (json: string) => {
      dispatchCalls += 1;
      const envelope = JSON.parse(json) as {
        command: Record<string, unknown>;
        metadata: { authorship: string; timestamp: number };
      };
      if (envelope.metadata?.authorship !== "agent:webmcp") {
        throw "unexpected authorship on webmcp dispatch";
      }
      const command = envelope.command;
      let inverseApply: UndoFn;
      let redoApply: UndoFn;
      switch (command.type) {
        case "CreateEntity": {
          const id = command.id as string;
          if (doc.entities.some((e) => e.id === id)) {
            throw `Duplicate entity id: ${id}`;
          }
          const entity: FakeEntity = {
            id,
            name: command.name as string,
            components: clone((command.components as FakeComponent[]) ?? []),
          };
          doc.entities.push(entity);
          inverseApply = () => {
            const index = doc.entities.findIndex((e) => e.id === id);
            if (index >= 0) doc.entities.splice(index, 1);
          };
          redoApply = () => {
            if (!doc.entities.some((e) => e.id === id)) {
              doc.entities.push(clone(entity));
            }
          };
          break;
        }
        case "DeleteEntity": {
          const id = command.id as string;
          const index = doc.entities.findIndex((e) => e.id === id);
          if (index < 0) throw `Entity not found: ${id}`;
          const [captured] = doc.entities.splice(index, 1);
          const childIds: string[] = [];
          for (const other of doc.entities) {
            if (other.parent === id) {
              delete other.parent;
              childIds.push(other.id);
            }
          }
          inverseApply = () => {
            doc.entities.splice(
              Math.min(index, doc.entities.length),
              0,
              captured,
            );
            for (const childId of childIds) {
              const child = doc.entities.find((e) => e.id === childId);
              if (child) child.parent = id;
            }
          };
          redoApply = () => {
            const at = doc.entities.findIndex((e) => e.id === id);
            if (at >= 0) doc.entities.splice(at, 1);
            for (const other of doc.entities) {
              if (other.parent === id) delete other.parent;
            }
          };
          break;
        }
        case "RenameEntity": {
          const entity = findEntity(command.entity_id as string);
          const previous = entity.name;
          entity.name = command.new_name as string;
          inverseApply = () => {
            entity.name = previous;
          };
          redoApply = () => {
            entity.name = command.new_name as string;
          };
          break;
        }
        case "AddComponent": {
          const entity = findEntity(command.entity_id as string);
          const typeId = command.type_id as string;
          if (entity.components.some((c) => c.type_id === typeId)) {
            throw `Component already exists: ${typeId}`;
          }
          entity.components.push({
            type_id: typeId,
            values: clone((command.values as Record<string, unknown>) ?? {}),
          });
          inverseApply = () => {
            entity.components = entity.components.filter(
              (c) => c.type_id !== typeId,
            );
          };
          redoApply = () => {
            if (!entity.components.some((c) => c.type_id === typeId)) {
              entity.components.push({
                type_id: typeId,
                values: clone(
                  (command.values as Record<string, unknown>) ?? {},
                ),
              });
            }
          };
          break;
        }
        case "RemoveComponent": {
          const entity = findEntity(command.entity_id as string);
          const typeId = command.type_id as string;
          const index = entity.components.findIndex(
            (c) => c.type_id === typeId,
          );
          if (index < 0) throw `ComponentNotFound: ${typeId}`;
          const [captured] = entity.components.splice(index, 1);
          inverseApply = () => {
            entity.components.splice(
              Math.min(index, entity.components.length),
              0,
              captured,
            );
          };
          redoApply = () => {
            entity.components = entity.components.filter(
              (c) => c.type_id !== typeId,
            );
          };
          break;
        }
        case "SetComponentField": {
          const entity = findEntity(command.entity_id as string);
          const component = findComponent(entity, command.type_id as string);
          const previous = clone(
            setDotted(
              component.values,
              command.field_path as string,
              clone(command.value),
            ),
          );
          inverseApply = () => {
            setDotted(component.values, command.field_path as string, previous);
          };
          redoApply = () => {
            setDotted(
              component.values,
              command.field_path as string,
              clone(command.value),
            );
          };
          break;
        }
        case "SetComponentFieldOnMultiple": {
          const ids = command.entity_ids as string[];
          const typeId = command.type_id as string;
          const fieldPath = command.field_path as string;
          const previousById = new Map<string, unknown>();
          for (const id of ids) {
            const component = findComponent(findEntity(id), typeId);
            previousById.set(
              id,
              clone(
                setDotted(component.values, fieldPath, clone(command.value)),
              ),
            );
          }
          inverseApply = () => {
            for (const id of ids) {
              const component = findComponent(findEntity(id), typeId);
              setDotted(component.values, fieldPath, previousById.get(id));
            }
          };
          redoApply = () => {
            for (const id of ids) {
              const component = findComponent(findEntity(id), typeId);
              setDotted(component.values, fieldPath, clone(command.value));
            }
          };
          break;
        }
        case "ReparentEntity": {
          const entity = findEntity(command.entity_id as string);
          const newParent = command.new_parent as string | undefined;
          if (newParent !== undefined) {
            let cursor: string | undefined = newParent;
            while (cursor !== undefined) {
              if (cursor === entity.id) {
                throw `Reparent would create cycle through ${entity.id}`;
              }
              cursor = doc.entities.find((e) => e.id === cursor)?.parent;
            }
          }
          const previousParent = entity.parent;
          if (newParent === undefined) delete entity.parent;
          else entity.parent = newParent;
          inverseApply = () => {
            if (previousParent === undefined) delete entity.parent;
            else entity.parent = previousParent;
          };
          redoApply = () => {
            if (newParent === undefined) delete entity.parent;
            else entity.parent = newParent;
          };
          break;
        }
        default:
          throw `unsupported fake command: ${String(command.type)}`;
      }
      // A new dispatch truncates any redo tail (Rust log semantics).
      log.length = cursor + 1;
      log.push({ undo: inverseApply, redo: redoApply });
      cursor += 1;
      revisionCounter += 1;
      return JSON.stringify({ inverse: { type: command.type }, snapshot: doc });
    },
    // TASK-509: Rust-like legacy undo/redo — the returned string IS
    // the post-operation snapshot; empty history throws the exact
    // TASK-481 typed message instead of succeeding silently.
    undo: () => {
      if (cursor < 0) {
        throw "Nothing to undo — the scene history is empty";
      }
      log[cursor].undo();
      cursor -= 1;
      revisionCounter += 1;
      return JSON.stringify(doc);
    },
    redo: () => {
      if (cursor >= log.length - 1) {
        throw "Nothing to redo — the scene history is at its latest entry";
      }
      cursor += 1;
      log[cursor].redo();
      revisionCounter += 1;
      return JSON.stringify(doc);
    },
    // TASK-509: attributed envelopes, captured atomically with the
    // operation (revision + log of THIS undo/redo, failures typed).
    undo_operation: () => {
      if (cursor < 0) {
        return JSON.stringify({
          outcome: "failed",
          code: "nothing_to_undo",
          message: "Nothing to undo — the scene history is empty",
          applied: false,
        });
      }
      log[cursor].undo();
      cursor -= 1;
      revisionCounter += 1;
      return JSON.stringify({
        outcome: "applied",
        snapshot: doc,
        revision: `${revisionCounter}:${doc.scene_id}`,
        log: {
          size: log.length,
          cursor,
          can_undo: cursor >= 0,
          can_redo: cursor < log.length - 1,
          dirty: true,
        },
      });
    },
    redo_operation: () => {
      if (cursor >= log.length - 1) {
        return JSON.stringify({
          outcome: "failed",
          code: "nothing_to_redo",
          message: "Nothing to redo — the scene history is at its latest entry",
          applied: false,
        });
      }
      cursor += 1;
      log[cursor].redo();
      revisionCounter += 1;
      return JSON.stringify({
        outcome: "applied",
        snapshot: doc,
        revision: `${revisionCounter}:${doc.scene_id}`,
        log: {
          size: log.length,
          cursor,
          can_undo: cursor >= 0,
          can_redo: cursor < log.length - 1,
          dirty: true,
        },
      });
    },
    // TASK-269 fake graphic lane: canned report/snapshot over
    // the real gateway contract (the Rust core is proven by
    // tests/playground_graphic.rs + the browser smoke).
    playground_run_graphic: (json: string) => {
      const flow = JSON.parse(json) as {
        flow_id: string;
        steps: Array<Record<string, unknown>>;
      };
      return JSON.stringify({
        flow_id: flow.flow_id,
        scene_path: "graphic-session",
        steps: flow.steps.map((step, index) => ({
          index,
          kind: String(step.step ?? "?"),
          status: "ok",
          detail: {},
        })),
        completed: true,
      });
    },
    playground_snapshot_graphic: () => ({
      scene: {
        scene_id: doc.scene_id,
        name: doc.name,
        version: doc.version,
        entity_count: doc.entities.length,
        document_revision: `${revisionCounter}:${doc.scene_id}`,
      },
      document_revision: `${revisionCounter}:${doc.scene_id}`,
      pending_changes: [],
      experiments: [],
      annotations: [],
      not_run: ["assistant-provider: fake session"],
    }),
  };

  return {
    bridge,
    doc,
    get dispatchCalls() {
      return dispatchCalls;
    },
    /** TASK-794: deterministic two-instance rig + chest walk key. */
    installRigFixture(): void {
      const bones: FakeRigBone[] = [
        { id: "root", name: "root" },
        { id: "chest", name: "chest" },
        { id: "forearm_left", name: "forearm_left" },
      ];
      const definition: FakeRigDefinition = {
        id: "biped_definition",
        skeleton: { bones },
        slot_rig: { skins: [{ id: "default" }] },
      };
      const walkClip = (name: string): FakeRigClip => ({
        name,
        duration_ms: 1000,
        tracks: [
          {
            bone: "chest",
            rotation: [
              { time_ms: 0, rotation_rad: 0.25 },
              { time_ms: 500, rotation_rad: 0.1 },
            ],
          },
        ],
      });
      const heroBClip = walkClip("walk");
      const heroB: FakeRigInstance = {
        id: "hero_b",
        definition_id: definition.id,
        active_skin: "default",
        pose: { name: "rest", overrides: {} },
        clips: [heroBClip],
        active_clip: "walk",
      };
      const defaultInstance: FakeRigInstance = {
        id: "biped_default_instance",
        definition_id: definition.id,
        active_skin: "default",
        pose: { name: "rest", overrides: {} },
        clips: [],
        active_clip: null,
      };
      rigState = {
        format_version: 2,
        skeleton: { bones: clone(bones) },
        slot_rig: { skins: [{ id: "default" }] },
        active_skin: "default",
        pose: { name: "rest", overrides: {} },
        clips: [],
        active_clip: null,
        definitions: [definition],
        instances: [defaultInstance, heroB],
        selected_instance: "hero_b",
      };
      rigRevision = fakeRigRevision(rigState);
    },
    /** TASK-794: drop the rig state (scene without a rig). */
    clearRig(): void {
      rigState = null;
      rigRevision = null;
    },
    /** TASK-794: switch the open graphic session (same rig state). */
    switchScene(sceneId: string, name = "Second"): void {
      doc.scene_id = sceneId;
      doc.name = name;
    },
    rigState: () => (rigState ? clone(rigState) : null),
    rigRevision: () => rigRevision,
  };
}

function makeEmptyBridge(): WindowWithBridge {
  return {
    get_scene_snapshot: () => "",
    get_scene_revision: () => "",
    dispatch_command: () => {
      throw "no document";
    },
    undo: () => "{}",
  };
}

// ── catalog derivation recomputed from the committed golden ───────────────

async function recomputeDerivedFromGolden(): Promise<Array<[string, string]>> {
  // Dynamic specifier keeps this dependency-free under the bare
  // `tsc` node-proof compile (no @types/node in the frontend).
  const fsModule = (await import("node:f" + "s")) as {
    readFileSync(path: string, encoding: "utf8"): string;
  };
  const cwd =
    (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? ".";
  const golden = JSON.parse(
    fsModule.readFileSync(
      `${cwd}/crates/editor-protocol/capabilities.json`,
      "utf8",
    ),
  ) as {
    capabilities: Array<{ id: string; api: string; operation: string }>;
    passports: Array<{
      id: string;
      implemented: boolean;
      surfaces: string[];
    }>;
  };
  const passports = new Map(golden.passports.map((p) => [p.id, p]));
  const derived: Array<[string, string]> = [];
  const seen = new Set<string>();
  for (const cap of golden.capabilities) {
    const passport = passports.get(cap.id);
    if (!passport?.implemented || !passport.surfaces.includes("web-mcp")) {
      continue;
    }
    let name: string | null = null;
    if (cap.api === "editor-mcp" || cap.api === "editor-cli") {
      name = cap.operation;
    } else if (
      cap.api === "frontend-editor-commands" &&
      cap.id === "edit.undo"
    ) {
      name = "scene.undo";
    }
    if (name === null || seen.has(name)) continue;
    seen.add(name);
    derived.push([name, cap.id]);
  }
  return derived;
}

// ── TASK-331 TS↔Rust wire-contract golden ─────────────────────────────────

interface WireContractGolden {
  error_codes: string[];
  scene_snapshot: unknown;
  pending_change_set: {
    id: string;
    origin: string;
    actor: string;
    rationale: string;
    ops: Array<Record<string, unknown>>;
    submitted_at_ms: number;
    base_revision?: string;
  };
  typed_error: Record<string, unknown>;
}

/**
 * Loads the committed Rust-generated wire-contract golden. Same
 * dynamic-specifier trick as the capabilities loader above (no
 * @types/node in the frontend). The file is generated by
 * `crates/editor-protocol/tests/wire_contract.rs` from the real
 * `SceneDocument` / `PendingChangeSet` / `ProposalError` serde;
 * regenerate with `WIRE_CONTRACT_UPDATE=1 cargo test -p
 * editor-protocol --test wire_contract`.
 */
async function loadWireContractGolden(): Promise<WireContractGolden> {
  const fsModule = (await import("node:f" + "s")) as {
    readFileSync(path: string, encoding: "utf8"): string;
  };
  const cwd =
    (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? ".";
  const text = fsModule.readFileSync(
    `${cwd}/crates/editor-protocol/wire-contract.json`,
    "utf8",
  );
  return JSON.parse(text) as WireContractGolden;
}

// ── proof ───────────────────────────────────────────────────────────────────

const EXPECTED_TOOL_NAMES_SORTED = [
  "anim.assign",
  "anim.clip_list",
  "anim.clip_upsert",
  "anim.marker_add",
  "asset.create_tile_layer",
  "asset.erase_tile",
  "asset.open",
  "asset.paint_tile",
  "build.cancel",
  "build.plan",
  "build.prepare",
  "build.status",
  "build.verify",
  "capabilities.list",
  "component.add",
  "component.remove",
  "component.schemas",
  "component.set_field",
  "component.set_field_multiple",
  "describe",
  "discover",
  "entity.create",
  "entity.delete",
  "entity.get",
  "entity.list",
  "entity.rename",
  "entity.reparent",
  "entity.templates",
  "inspect",
  "logic.apply_command",
  "logic.bind",
  "logic.open",
  "logic.validate",
  "playground.run",
  "playground.snapshot",
  "rig.edit_clip_rotation_key",
  "rig.get",
  "rig.set_instance_bone_rotation",
  "runtime.batch",
  "runtime.cancel",
  "runtime.close",
  "runtime.inspect",
  "runtime.launch",
  "runtime.step",
  "runtime.tape",
  "scene.get",
  "scene.undo",
];

async function main(): Promise<void> {
  // Catalog derivation parity with the committed golden (TASK-196):
  // the generated TS catalog must equal the rule recomputed here
  // from capabilities.json, in derivation order.
  const derived = await recomputeDerivedFromGolden();
  eq(
    WEBMCP_CATALOG.map((entry) => [entry.toolName, entry.passportId]),
    derived,
    "catalog: generated entries equal capabilities.json derivation (order + passport ids)",
  );
  eq(derived.length, 42, "catalog: 42 derived tools");

  const session = makeFakeBridge();
  const gateway = createEditorGateway(session.bridge);

  // Detection: absent/malformed modelContext is unsupported, never throws.
  eq(
    detectModelContext(null, null),
    null,
    "detect: null navigator+document unsupported",
  );
  eq(detectModelContext({}, null), null, "detect: no modelContext unsupported");
  eq(
    detectModelContext({ modelContext: {} }, null),
    null,
    "detect: modelContext without registerTool unsupported",
  );
  check(
    detectModelContext(
      { modelContext: { registerTool: () => undefined } },
      null,
    ) !== null,
    "detect: navigator registerTool function supported",
  );
  check(
    detectModelContext(
      {},
      { modelContext: { registerTool: () => undefined } },
    ) !== null,
    "detect: document.modelContext fallback supported (Chromium 160/161)",
  );
  eq(
    detectModelContext(null, {}),
    null,
    "detect: empty document modelContext unsupported",
  );

  // Unsupported adapter: isSupported false, zero registrations, no throw.
  const unsupportedCtx = new FakeModelContext();
  const unsupported = createWebMcpAdapter({
    gateway,
    modelContext: null,
  });
  eq(unsupported.isSupported(), false, "unsupported: isSupported() false");
  eq(unsupported.register(), false, "unsupported: register() returns false");
  eq(unsupportedCtx.tools.size, 0, "unsupported: zero registrations made");

  // Supported adapter over the real gateway + simulated client.
  const client = new FakeModelContext();
  const adapter = createWebMcpAdapter({
    gateway,
    modelContext: client,
    getSelection: () => ({
      selectedEntityId: "e1",
      selectedEntityIds: ["e1"],
    }),
    now: () => 1700000000000,
    generateEntityId: () => "ent-new",
  });
  eq(adapter.isSupported(), true, "supported: isSupported() true");
  eq(adapter.register(), true, "supported: register() true");
  eq(
    [...client.tools.keys()].sort(),
    EXPECTED_TOOL_NAMES_SORTED,
    "supported: exactly 47 tools registered (42 derived + 5 TASK-589 session build)",
  );
  eq(
    adapter.tools().length,
    WEBMCP_CATALOG.length + 5,
    "supported: descriptor count equals catalog + 5 session build tools (no executor gaps)",
  );
  eq(
    client.registerCalls,
    47,
    "supported: one registration per tool (42 derived + 5 session)",
  );
  eq(adapter.register(), true, "supported: second register() idempotent");
  eq(client.tools.size, 47, "supported: still 47 tools after re-register");
  eq(
    client.registerCalls,
    47,
    "supported: re-register made no duplicate registrations",
  );

  // discover / describe / capabilities.list over the derived catalog.
  // TASK-628: 47 tools now exceed the default 20-item page; ask
  // for one full page so the derivation checks below see every
  // derived entry (total is asserted separately).
  const discovered = await client.executeTool("discover", { limit: 100 });
  eq(discovered.ok, true, "discover: ok");
  eq(
    discovered.total,
    47,
    "discover: total 47 tools (42 derived + 5 session build)",
  );
  check(
    (discovered.items as Array<Record<string, unknown>>).some(
      (item) => item.operation === "entity.rename",
    ),
    "discover: lists entity.rename",
  );
  check(
    (discovered.items as Array<Record<string, unknown>>).some(
      (item) => item.id === "edit.undo" && item.operation === "scene.undo",
    ),
    "discover: edit.undo passport derives scene.undo tool",
  );
  const discoverComponents = await client.executeTool("discover", {
    query: "component",
  });
  check(
    (discoverComponents.items as Array<Record<string, unknown>>).every(
      (item) =>
        String(item.id).includes("component") ||
        String(item.operation).includes("component"),
    ),
    "discover query=component: only component tools",
  );
  const discoverBad = await client.executeTool("discover", { limit: 0 });
  eq(
    (discoverBad.error as Record<string, unknown>).code,
    "invalid_input",
    "discover limit=0: invalid_input (TASK-176 code)",
  );
  const described = await client.executeTool("describe", {
    id: "entity.rename",
  });
  eq(described.ok, true, "describe by tool name: ok");
  eq(described.id, "entity.rename", "describe: passport id");
  eq(
    described.required_permission,
    "project.external-write",
    "describe: required permission derived from passport",
  );
  const describedUndo = await client.executeTool("describe", {
    id: "edit.undo",
  });
  eq(
    describedUndo.webmcp_tool,
    "scene.undo",
    "describe by passport id: undo tool name",
  );
  const describeMissing = await client.executeTool("describe", {
    id: "editor-webmcp.nope",
  });
  eq(
    (describeMissing.error as Record<string, unknown>).code,
    "not_found",
    "describe unknown id: not_found (TASK-176 code)",
  );
  const listed = await client.executeTool("capabilities.list", {});
  eq(listed.ok, true, "capabilities.list: ok");
  eq(
    listed.total,
    47,
    "capabilities.list: total 47 (42 derived + 5 session build)",
  );
  eq(
    (listed.items as Array<Record<string, unknown>>)[0].id,
    "scene.get",
    "capabilities.list: first derived entry is scene.get (inventory order)",
  );

  // inspect / scene.get / entity reads over the open session document.
  const inspected = await client.executeTool("inspect", {});
  eq(inspected.ok, true, "inspect: ok");
  eq(inspected.scene_id, "scene-1", "inspect: open scene id");
  eq(inspected.entity_count, 2, "inspect: entity_count 2");
  eq(
    (inspected.selection as Record<string, unknown>).selected_entity_id,
    "e1",
    "inspect: selection context carries selected entity",
  );
  const inspectedPaged = await client.executeTool("inspect", {
    limit: 1,
    offset: 2,
  });
  eq(
    (inspectedPaged.entities as unknown[]).length,
    0,
    "inspect offset past end: empty bounded page (no whole-doc dump)",
  );
  const got = await client.executeTool("scene.get", {});
  eq(got.ok, true, "scene.get: ok");
  eq(got.name, "Main", "scene.get: open document name");

  const entityGot = await client.executeTool("entity.get", {
    entity_id: "e1",
  });
  eq(entityGot.ok, true, "entity.get: ok");
  eq(
    (
      (entityGot.entity as Record<string, unknown>).components as Array<
        Record<string, unknown>
      >
    )[0].type_id,
    "Transform2D",
    "entity.get: components included",
  );
  const entityGhost = await client.executeTool("entity.get", {
    entity_id: "ghost",
  });
  eq(
    (entityGhost.error as Record<string, unknown>).code,
    "not_found",
    "entity.get unknown entity: not_found",
  );
  const entityListed = await client.executeTool("entity.list", {
    limit: 1,
    offset: 0,
  });
  eq(entityListed.total, 2, "entity.list: total 2");
  eq(
    (entityListed.entities as unknown[]).length,
    1,
    "entity.list limit=1: bounded page of 1",
  );
  eq(entityListed.next_offset, 1, "entity.list: next_offset 1");

  // component.schemas via bridge list_schemas read (bounded).
  const schemas = await client.executeTool("component.schemas", {});
  eq(schemas.ok, true, "component.schemas: ok");
  eq(schemas.total, 2, "component.schemas: total 2 from session bridge");
  eq(
    (schemas.schemas as Array<Record<string, unknown>>)[0].type_id,
    "Transform2D",
    "component.schemas: first schema Transform2D",
  );

  // ── writes through the dispatcher, each + shared-history undo ──
  const snapshotEntity = async (id: string) => {
    const snap = await gateway.getSceneSnapshot();
    if (!snap.ok) throw new Error("session snapshot unreadable");
    return (snap.value as { entities: FakeEntity[] }).entities.find(
      (e) => e.id === id,
    );
  };
  const undoOk = async (label: string) => {
    const undone = await client.executeTool("scene.undo", {});
    eq(undone.ok, true, `${label}: scene.undo ok`);
  };

  // TASK-810: entity.templates lists the canonical templates resolved
  // in Rust; entity.create template=visible materializes their values
  // in one dispatch with one undo.
  const templates = await client.executeTool("entity.templates", {});
  eq(templates.ok, true, "entity.templates: ok");
  eq(templates.total, 2, "entity.templates: two canonical templates");
  eq(
    (templates.templates as Array<Record<string, unknown>>).map((t) => t.id),
    ["empty", "visible"],
    "entity.templates: ids empty + visible",
  );
  const templateDispatchBefore = session.dispatchCalls;
  const templated = await client.executeTool("entity.create", {
    name: "Starter",
    template: "visible",
  });
  eq(templated.ok, true, "entity.create template=visible: ok");
  eq(
    session.dispatchCalls - templateDispatchBefore,
    1,
    "entity.create template=visible: one dispatch",
  );
  eq(
    (await snapshotEntity("ent-new"))?.components,
    [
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
          material_preset: "None",
        },
      },
    ],
    "entity.create template=visible: Transform2D + Sprite2D with resolved values",
  );
  await undoOk("create template=visible");
  eq(
    await snapshotEntity("ent-new"),
    undefined,
    "entity.create template=visible undo: entity gone from session document",
  );
  // template + components are mutually exclusive; unknown template fails
  // typed and dispatches nothing.
  const bothInputs = await client.executeTool("entity.create", {
    name: "Both",
    template: "visible",
    components: [],
  });
  eq(
    (bothInputs.error as Record<string, unknown>).code,
    "invalid_input",
    "entity.create template+components: invalid_input",
  );
  const unknownDispatchBefore = session.dispatchCalls;
  const unknownTemplate = await client.executeTool("entity.create", {
    name: "Ghost",
    template: "nope",
  });
  eq(
    (unknownTemplate.error as Record<string, unknown>).code,
    "invalid_input",
    "entity.create unknown template: invalid_input",
  );
  eq(
    session.dispatchCalls,
    unknownDispatchBefore,
    "entity.create unknown template: nothing dispatched",
  );

  // entity.create (injected id) → visible → undo removes it.
  const created = await client.executeTool("entity.create", {
    name: "Minion",
  });
  eq(created.ok, true, "entity.create: ok");
  eq(created.entity_id, "ent-new", "entity.create: returns generated id");
  eq(
    (await snapshotEntity("ent-new"))?.name,
    "Minion",
    "entity.create: session document shows new entity",
  );
  eq(
    (await snapshotEntity("ent-new"))?.components,
    [],
    "entity.create minimal: historical empty components contract",
  );
  await undoOk("create");
  eq(
    await snapshotEntity("ent-new"),
    undefined,
    "entity.create undo: entity gone from session document",
  );

  // entity.rename → visible → undo restores.
  const renamed = await client.executeTool("entity.rename", {
    entity_id: "e1",
    new_name: "Hero",
  });
  eq(renamed.ok, true, "entity.rename: ok");
  eq(
    (await snapshotEntity("e1"))?.name,
    "Hero",
    "entity.rename: session document shows tool rename (same store)",
  );
  await undoOk("rename");
  eq(
    (await snapshotEntity("e1"))?.name,
    "Player",
    "entity.rename undo: pre-tool name restored",
  );

  // component.set_field → undo restores previous dotted value.
  const setField = await client.executeTool("component.set_field", {
    entity_id: "e1",
    type_id: "Transform2D",
    field_path: "translation.x",
    value: 42,
  });
  eq(setField.ok, true, "component.set_field: ok");
  eq(
    session.doc.entities[0].components[0].values.translation,
    { x: 42, y: 0 },
    "component.set_field applied to session document",
  );
  await undoOk("set_field");
  eq(
    session.doc.entities[0].components[0].values.translation,
    { x: 0, y: 0 },
    "component.set_field undo: previous value restored",
  );

  // component.set_field_multiple → one history entry, undo restores both.
  const setMulti = await client.executeTool("component.set_field_multiple", {
    entity_ids: ["e1", "e2"],
    type_id: "Transform2D",
    field_path: "translation.x",
    value: 9,
  });
  eq(setMulti.ok, true, "component.set_field_multiple: ok");
  eq(
    session.doc.entities.map(
      (e) => (e.components[0].values.translation as { x: number }).x,
    ),
    [9, 9],
    "component.set_field_multiple applied to both entities",
  );
  await undoOk("set_field_multiple");
  eq(
    session.doc.entities.map(
      (e) => (e.components[0].values.translation as { x: number }).x,
    ),
    [0, 5],
    "component.set_field_multiple undo: both previous values restored",
  );

  // component.add / remove round-trip through entity.get.
  const added = await client.executeTool("component.add", {
    entity_id: "e1",
    type_id: "Sprite2D",
    values: { tint: "red" },
  });
  eq(added.ok, true, "component.add: ok");
  eq(
    (await snapshotEntity("e1"))?.components.length,
    2,
    "component.add: session entity has 2 components",
  );
  const removed = await client.executeTool("component.remove", {
    entity_id: "e1",
    type_id: "Sprite2D",
  });
  eq(removed.ok, true, "component.remove: ok");
  eq(
    (await snapshotEntity("e1"))?.components.length,
    1,
    "component.remove: session entity back to 1 component",
  );
  await undoOk("remove");
  eq(
    (await snapshotEntity("e1"))?.components.length,
    2,
    "component.remove undo: component restored with captured values",
  );
  await undoOk("add");
  eq(
    (await snapshotEntity("e1"))?.components.length,
    1,
    "component.add undo: added component removed",
  );

  // entity.reparent under e1, then to root; undo walks back.
  const reparented = await client.executeTool("entity.reparent", {
    entity_id: "e2",
    new_parent: "e1",
  });
  eq(reparented.ok, true, "entity.reparent to parent: ok");
  eq(
    (await snapshotEntity("e2"))?.parent,
    "e1",
    "entity.reparent: session parent updated",
  );
  const reparentRoot = await client.executeTool("entity.reparent", {
    entity_id: "e2",
  });
  eq(reparentRoot.ok, true, "entity.reparent to root: ok");
  eq(
    (await snapshotEntity("e2"))?.parent,
    undefined,
    "entity.reparent to root: parent cleared",
  );
  await undoOk("reparent-root");
  eq(
    (await snapshotEntity("e2"))?.parent,
    "e1",
    "entity.reparent undo: previous parent restored",
  );
  await undoOk("reparent-parent");
  eq(
    (await snapshotEntity("e2"))?.parent,
    undefined,
    "entity.reparent undo: root restored",
  );

  // entity.delete of the created entity shape + undo restore.
  const created2 = await client.executeTool("entity.create", {
    name: "Temp",
  });
  eq(created2.ok, true, "entity.create (delete fixture): ok");
  const deleted = await client.executeTool("entity.delete", {
    entity_id: "ent-new",
  });
  eq(deleted.ok, true, "entity.delete: ok");
  eq(
    await snapshotEntity("ent-new"),
    undefined,
    "entity.delete: entity gone from session document",
  );
  await undoOk("delete");
  eq(
    (await snapshotEntity("ent-new"))?.name,
    "Temp",
    "entity.delete undo: entity restored",
  );
  await undoOk("create-fixture");
  check(
    session.dispatchCalls >= 9,
    "writes all routed through gateway dispatcher (dispatchCalls >= 9)",
  );

  // Validation + dispatcher error mapping (TASK-176 codes).
  const renameMissing = await client.executeTool("entity.rename", {
    entity_id: "e1",
  });
  eq(
    (renameMissing.error as Record<string, unknown>).code,
    "invalid_input",
    "rename without new_name: invalid_input",
  );
  const renameGhost = await client.executeTool("entity.rename", {
    entity_id: "ghost",
    new_name: "X",
  });
  eq(
    (renameGhost.error as Record<string, unknown>).code,
    "not_found",
    "rename unknown entity: not_found (dispatcher rejection mapped)",
  );
  const multiEmpty = await client.executeTool("component.set_field_multiple", {
    entity_ids: [],
    type_id: "Transform2D",
    field_path: "translation.x",
    value: 1,
  });
  eq(
    (multiEmpty.error as Record<string, unknown>).code,
    "invalid_input",
    "set_field_multiple empty entity_ids: invalid_input",
  );
  const createNoName = await client.executeTool("entity.create", {});
  eq(
    (createNoName.error as Record<string, unknown>).code,
    "invalid_input",
    "entity.create without name: invalid_input",
  );
  const addBadValues = await client.executeTool("component.add", {
    entity_id: "e1",
    type_id: "Sprite2D",
    values: [1, 2],
  });
  eq(
    (addBadValues.error as Record<string, unknown>).code,
    "invalid_input",
    "component.add array values: invalid_input",
  );

  // No open document: structured not_found, GUI session untouched.
  const emptyGateway = createEditorGateway(makeEmptyBridge());
  const emptyClient = new FakeModelContext();
  const emptyAdapter = createWebMcpAdapter({
    gateway: emptyGateway,
    modelContext: emptyClient,
  });
  eq(emptyAdapter.register(), true, "empty session: registration still works");
  const emptyInspect = await emptyClient.executeTool("inspect", {});
  eq(emptyInspect.ok, false, "empty session inspect: not ok");
  eq(
    (emptyInspect.error as Record<string, unknown>).code,
    "not_found",
    "empty session inspect: not_found",
  );

  // TASK-269: playground workspace tools over the same gateway.
  const pgSnapshot = await client.executeTool("playground.snapshot", {});
  eq(pgSnapshot.ok, true, "playground.snapshot: ok");
  eq(pgSnapshot.tool, "playground.snapshot", "playground.snapshot: tool name");
  check(
    Array.isArray(pgSnapshot.pending_changes),
    "playground.snapshot: pending_changes array",
  );
  const pgRun = await client.executeTool("playground.run", {
    flow: {
      flow_id: "webmcp-flow-1",
      steps: [{ step: "discover", query: {} }, { step: "snapshot" }],
    },
  });
  eq(pgRun.ok, true, "playground.run: ok");
  eq(pgRun.completed, true, "playground.run: completed");
  eq(pgRun.flow_id, "webmcp-flow-1", "playground.run: flow_id passthrough");
  const pgBad = await client.executeTool("playground.run", {
    flow: { flow_id: "", steps: [] },
  });
  eq(
    (pgBad.error as Record<string, unknown>).code,
    "invalid_input",
    "playground.run bad flow: invalid_input",
  );
  const pgDescribed = await client.executeTool("describe", {
    id: "playground.run",
  });
  eq(pgDescribed.ok, true, "describe playground.run: found in catalog");

  // TASK-331: the Rust-generated wire-contract golden must match
  // the shapes this suite (fake bridge) and the bridge typed-error
  // parser expect. Regenerating the golden after a Rust serde change
  // breaks these assertions until the TS side is updated.
  const wireGolden = await loadWireContractGolden();
  eq(
    canonical(wireGolden.scene_snapshot),
    canonical(makeFakeBridge().doc),
    "wire golden: scene_snapshot equals the fake bridge document shape",
  );
  eq(
    canonical(wireGolden.pending_change_set),
    canonical({
      id: "cs-golden-1",
      origin: "Human",
      actor: "user",
      rationale: "wire-contract golden fixture",
      ops: [
        {
          type: "CreateEntity",
          id: "e3",
          name: "Coin",
          components: [
            {
              type_id: "Transform2D",
              values: { translation: { x: 1, y: 2 } },
            },
          ],
        },
      ],
      submitted_at_ms: 1700000000000,
      base_revision: "3:scene-1",
    }),
    "wire golden: pending_change_set shape",
  );
  eq(
    canonical(wireGolden.typed_error),
    canonical({
      code: "revision_conflict",
      message:
        "proposal revision conflict: expected base 3:scene-1, actual 4:scene-1; refusing to apply stale proposal",
      expected_revision: "3:scene-1",
      actual_revision: "4:scene-1",
    }),
    "wire golden: typed_error shape",
  );
  // The Rust-serialized op must be accepted by the TS fake bridge
  // (which mirrors the Rust dispatch semantics declared above).
  const goldenBridge = makeFakeBridge();
  const goldenDispatch = goldenBridge.bridge.dispatch_command;
  check(
    typeof goldenDispatch === "function",
    "wire golden: fake bridge exposes dispatch_command",
  );
  goldenDispatch!(
    JSON.stringify({
      command: wireGolden.pending_change_set.ops[0],
      metadata: { authorship: "agent:webmcp", timestamp: 1700000000000 },
    }),
  );
  eq(
    goldenBridge.doc.entities.length,
    3,
    "wire golden: fake bridge applies the Rust-serialized CreateEntity op",
  );
  eq(
    goldenBridge.doc.entities[2]?.name,
    "Coin",
    "wire golden: applied op created the golden entity",
  );
  // TASK-623: the bridge typed-error parser reads the Rust typed
  // error verbatim — `code`/`message` plus expected/actual revision
  // (asserted with the rest of the golden typed-error checks below;
  // this replaces the former SDK CLI-mapper check on the same case).

  // TASK-336: the golden publishes the full Rust `ErrorCode`
  // vocabulary; every code TS branches on must be declared there.
  // Renaming a consumed code in Rust and regenerating the golden
  // breaks this subset check until TS is updated.
  const goldenCodeSet = new Set(wireGolden.error_codes);
  eq(
    goldenCodeSet.size,
    wireGolden.error_codes.length,
    "wire golden: error_codes has no duplicates",
  );
  eq(
    [...wireGolden.error_codes].sort(),
    wireGolden.error_codes,
    "wire golden: error_codes is sorted",
  );
  const TS_CONSUMED_ERROR_CODES: readonly string[] = [
    // Codes the bridge/tests branch on or emit (TASK-623: formerly
    // `SDK_MAPPED_ERROR_CODES` from src/sdk; the Rust golden above
    // is the authority these are checked against):
    "not_found",
    "already_exists",
    "revision_conflict",
    "invalid_input",
    "incompatible_kit",
    "permission_denied",
    "store_error",
    // Typed WASM write lane (gateway receipts + importer throws):
    "unsupported",
    "invalid_actor",
    "invalid_format",
    "unknown_change_set",
    "service_unavailable",
    "dispatch_validation_failed",
    "dispatch_execution_failed",
    "dispatch_kernel_error",
    // TASK-709: load_project first-run absence branched on by
    // useSceneHandlers (`isNoSavedProjectError`):
    "no_saved_project",
  ];
  const undeclared = TS_CONSUMED_ERROR_CODES.filter(
    (code) => !goldenCodeSet.has(code),
  );
  eq(
    undeclared,
    [],
    "wire golden: every TS-consumed error code is declared in Rust",
  );
  check(
    goldenCodeSet.has("revision_conflict"),
    "wire golden: typed_error code is in error_codes",
  );
  // The typed-throw parser must read the golden typed error.
  const parsedTyped = parseTypedWasmError(
    JSON.stringify(wireGolden.typed_error),
  );
  eq(
    parsedTyped.code,
    "revision_conflict",
    "wire golden: parseTypedWasmError reads typed_error code",
  );
  check(
    parsedTyped.message.length > 0,
    "wire golden: parseTypedWasmError reads typed_error message",
  );
  eq(
    parsedTyped.expectedRevision,
    "3:scene-1",
    "TASK-623 wire golden: bridge parser conserves expected_revision",
  );
  eq(
    parsedTyped.actualRevision,
    "4:scene-1",
    "TASK-623 wire golden: bridge parser conserves actual_revision",
  );
  check(
    parsedTyped.recoveryRequired === undefined,
    "wire golden: ordinary typed_error carries no recovery diagnosis (TASK-421)",
  );
  // TASK-421: a recovery error keeps code/message verbatim and adds
  // structured diagnosis the parser surfaces without text parsing.
  const parsedRecovery = parseTypedWasmError(
    JSON.stringify({
      code: "apply_failed",
      message:
        "apply failed at op 1: apply of ChangeSet 'cs1' failed: RECOVERY REQUIRED: rollback failed for 1 gallery op(s) ['scenes/a.scene.json': boom]",
      index: 1,
      reason: "apply of ChangeSet 'cs1' failed: RECOVERY REQUIRED",
      cause: "injected gallery failure on call 2",
      recovery_required: true,
      divergent_resources: [
        {
          index: 0,
          target_path: "scenes/a.scene.json",
          error: "injected gallery failure on call 3",
        },
      ],
    }),
  );
  eq(
    parsedRecovery.code,
    "apply_failed",
    "TASK-421: recovery error keeps the apply_failed wire code",
  );
  check(
    parsedRecovery.recoveryRequired === true,
    "TASK-421: parser surfaces typed recovery_required",
  );
  eq(
    parsedRecovery.cause,
    "injected gallery failure on call 2",
    "TASK-421: parser surfaces the structured cause",
  );
  check(
    parsedRecovery.divergentResources?.length === 1 &&
      parsedRecovery.divergentResources[0].index === 0 &&
      parsedRecovery.divergentResources[0].targetPath ===
        "scenes/a.scene.json" &&
      parsedRecovery.divergentResources[0].error ===
        "injected gallery failure on call 3",
    "TASK-421: parser surfaces divergent resources typed",
  );
  // TASK-623: the bridge parser must conserve every consumed code
  // and its message verbatim (formerly the SDK CLI mapper loop).
  const EXPECTED_CONSUMED_CODES: readonly string[] = [
    "not_found",
    "already_exists",
    "revision_conflict",
    "invalid_input",
    "incompatible_kit",
    "permission_denied",
    "store_error",
    "no_saved_project",
  ];
  for (const code of EXPECTED_CONSUMED_CODES) {
    const parsed = parseTypedWasmError(
      JSON.stringify({ code, message: `golden probe for ${code}` }),
    );
    eq(parsed.code, code, `wire golden: bridge parser conserves code ${code}`);
    eq(
      parsed.message,
      `golden probe for ${code}`,
      `wire golden: bridge parser conserves message for ${code}`,
    );
  }

  // TASK-709: the load_project gate throws typed {code, message}
  // (producer shape from editor-bevy via
  // `editor_protocol::dispatch_error::typed_error_string`):
  // absence, corruption and IO carry distinct codes with the
  // historical messages verbatim, so `isNoSavedProjectError` can
  // branch on the code (legacy bare text only when code is null).
  const parsedAbsence = parseTypedWasmError(
    JSON.stringify({
      code: "no_saved_project",
      message: "project.json not found",
    }),
  );
  eq(
    parsedAbsence.code,
    "no_saved_project",
    "TASK-709: absence carries the no_saved_project wire code",
  );
  eq(
    parsedAbsence.message,
    "project.json not found",
    "TASK-709: absence keeps the historical message verbatim",
  );
  const parsedCorrupt = parseTypedWasmError(
    JSON.stringify({
      code: "invalid_format",
      message: "Parse error: expected value",
    }),
  );
  check(
    parsedCorrupt.code !== parsedAbsence.code,
    "TASK-709: corruption is not confused with absence",
  );
  const parsedLegacy = parseTypedWasmError("project.json not found");
  eq(
    parsedLegacy.code,
    null,
    "TASK-709: legacy plain throw carries no code (fallback precondition)",
  );
  eq(
    parsedLegacy.message,
    "project.json not found",
    "TASK-709: legacy plain throw keeps its raw text",
  );

  // TASK-498: coherent observation + own-result revision + typed
  // causes, over a stub gateway that exposes ONLY the coherent
  // observation (no separate snapshot/revision reads to recompose
  // a pair from) and scripted dispatch results. The interleaving
  // traps of the audit probe (foreign revision between reads,
  // later token after dispatch) cannot be fallen into here: the
  // adapter consumes the single observation and `result.revision`.
  let stubObservation: SceneObservation = {
    status: "ok",
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "e", name: "E", components: [] }],
    },
    revision: "1:A",
  };
  let stubDispatch: DispatchResult = { error: "unset stub dispatch" };
  const stubGateway: WebMcpGatewayLike = {
    observeSceneSnapshot: async () => stubObservation,
    dispatchCommand: async () => stubDispatch,
    // TASK-509: scripted attributed undo (unused by the TASK-498
    // cases above; the TASK-509 probes drive their own gateways).
    undoScene: async () => ({
      ok: false,
      op: "undo",
      error: "Nothing to undo — the scene history is empty",
      code: "nothing_to_undo",
      applied: false,
    }),
    bridge: {},
  };
  const stubClient = new FakeModelContext();
  const stubAdapter = createWebMcpAdapter({
    gateway: stubGateway,
    modelContext: stubClient,
  });
  eq(
    stubAdapter.register(),
    true,
    "TASK-498 stub: registration works over observe-only gateway",
  );
  const stubScene = await stubClient.executeTool("scene.get", {});
  eq(stubScene.ok, true, "TASK-498 read: coherent snapshot ok");
  eq(
    stubScene.revision,
    "1:A",
    "TASK-498 read: revision is the observation's own token",
  );
  eq(stubScene.scene_id, "A", "TASK-498 read: scene_id from same observation");
  const stubEntity = await stubClient.executeTool("entity.get", {
    entity_id: "e",
  });
  eq(stubEntity.ok, true, "TASK-498 entity.get: entity from coherent doc");

  stubObservation = { status: "ok", snapshot: {}, revision: "2:B" };
  const stubMalformed = await stubClient.executeTool("scene.get", {});
  eq(stubMalformed.ok, false, "TASK-498 malformed {}: not ok");
  eq(
    (stubMalformed.error as Record<string, unknown>).code,
    "store_error",
    "TASK-498 malformed {}: store_error (not empty success)",
  );
  eq(
    (stubMalformed.error as Record<string, unknown>).cause,
    "malformed_document",
    "TASK-498 malformed {}: typed cause",
  );

  stubObservation = { status: "unstable", attempts: 3 };
  const stubUnstable = await stubClient.executeTool("scene.get", {});
  eq(stubUnstable.ok, false, "TASK-498 unstable: not ok");
  eq(
    (stubUnstable.error as Record<string, unknown>).cause,
    "unstable",
    "TASK-498 unstable: typed cause, no attributed snapshot",
  );

  stubObservation = { status: "contended", access: "contended" };
  const stubContended = await stubClient.executeTool("scene.get", {});
  eq(
    (stubContended.error as Record<string, unknown>).code,
    "store_error",
    "TASK-498 contended: store_error",
  );
  eq(
    (stubContended.error as Record<string, unknown>).cause,
    "contended",
    "TASK-498 contended: typed cause",
  );

  stubObservation = {
    status: "error",
    error: "editor session lock poisoned",
    code: "session_poisoned",
  };
  const stubPoisoned = await stubClient.executeTool("scene.get", {});
  eq(
    (stubPoisoned.error as Record<string, unknown>).code,
    "store_error",
    "TASK-498 poisoned: store_error",
  );
  eq(
    (stubPoisoned.error as Record<string, unknown>).cause,
    "session_poisoned",
    "TASK-498 poisoned: gateway code conserved verbatim",
  );
  eq(
    (stubPoisoned.error as Record<string, unknown>).message,
    "editor session lock poisoned",
    "TASK-498 poisoned: message verbatim",
  );

  stubObservation = { status: "ok", snapshot: null, revision: "0:" };
  const stubNoScene = await stubClient.executeTool("scene.get", {});
  eq(
    (stubNoScene.error as Record<string, unknown>).code,
    "not_found",
    "TASK-498 no open scene: not_found preserved",
  );

  // TASK-508: mutations now observe the coherent pre-state first
  // (to attribute the effect), so the stub observation must be a
  // valid open document for the dispatch-error cases below.
  stubObservation = {
    status: "ok",
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "e", name: "E", components: [] }],
    },
    revision: "1:A",
  };
  stubDispatch = { error: "Bridge unavailable", code: "export_not_available" };
  const stubExport = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(
    (stubExport.error as Record<string, unknown>).code,
    "store_error",
    "TASK-498 export_not_available: store_error, not caller blame",
  );
  eq(
    (stubExport.error as Record<string, unknown>).cause,
    "export_not_available",
    "TASK-498 export_not_available: typed cause conserved",
  );

  stubDispatch = {
    error: "proposal revision conflict: expected base 1:A, actual 3:A",
    code: "revision_conflict",
  };
  const stubConflict = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(
    (stubConflict.error as Record<string, unknown>).cause,
    "revision_conflict",
    "TASK-498 revision_conflict: typed cause conserved",
  );

  stubDispatch = { error: "Entity not found: e", code: "invalid_input" };
  const stubCodeWins = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(
    (stubCodeWins.error as Record<string, unknown>).code,
    "invalid_input",
    "TASK-498 explicit code wins over not-found text",
  );
  eq(
    (stubCodeWins.error as Record<string, unknown>).cause,
    "invalid_input",
    "TASK-498 explicit invalid_input: cause conserved",
  );

  stubDispatch = { error: "Entity not found: ghost" };
  const stubLegacy = await stubClient.executeTool("entity.rename", {
    entity_id: "ghost",
    new_name: "n",
  });
  eq(
    (stubLegacy.error as Record<string, unknown>).code,
    "not_found",
    "TASK-498 legacy no-code: text lane still maps not_found",
  );
  check(
    !("cause" in (stubLegacy.error as Record<string, unknown>)),
    "TASK-498 legacy no-code: no invented cause field",
  );

  // TASK-508: the old stub accredited `{snapshot:{}}` as a
  // successful rename — that false success is exactly what this
  // task removes. A confirmed mutation now needs a well-formed
  // result whose snapshot carries the requested effect.
  const renamedDoc = {
    version: "1",
    scene_id: "A",
    name: "A",
    entities: [{ id: "e", name: "n", components: [] }],
  };
  stubDispatch = {
    snapshot: renamedDoc,
    revision: "3:A",
    inverse: { type: "RenameEntity" },
  };
  const stubMutation = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubMutation.ok, true, "TASK-498 mutation: ok");
  eq(
    stubMutation.revision,
    "3:A",
    "TASK-498 mutation: revision from own DispatchResult",
  );

  stubDispatch = {
    snapshot: renamedDoc,
    revision: null,
    inverse: { type: "RenameEntity" },
  };
  const stubMutationUnknown = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(
    stubMutationUnknown.revision,
    null,
    "TASK-498 mutation: explicit unknown revision stays null",
  );

  // ── TASK-508: malformed / sin-efecto / no-op / indeterminate ──
  // (Node proof over a simulated bridge gateway — the real-browser
  // WebMCP witness stays NOT_RUN pending TASK-498's Chrome lane.)
  const stubErr = (r: Record<string, unknown>) =>
    r.error as Record<string, unknown>;
  stubDispatch = {} as DispatchResult;
  const stubEmpty = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubEmpty.ok, false, "TASK-508 malformed {}: never ok");
  eq(
    stubErr(stubEmpty).cause,
    "malformed_dispatch_result",
    "TASK-508 malformed {}: typed cause",
  );
  eq(
    stubErr(stubEmpty).code,
    "store_error",
    "TASK-508 malformed {}: store_error",
  );

  stubDispatch = "unrelated" as unknown as DispatchResult;
  const stubBare = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubBare.ok, false, "TASK-508 malformed string result: never ok");
  eq(
    stubErr(stubBare).cause,
    "malformed_dispatch_result",
    "TASK-508 malformed string result: typed cause",
  );

  stubDispatch = {
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "e", name: "E", components: [] }],
    },
    revision: "2:A",
    inverse: { type: "RenameEntity" },
  };
  const stubNoEffect = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubNoEffect.ok, false, "TASK-508 rename sin efecto: never ok");
  eq(
    stubErr(stubNoEffect).cause,
    "effect_unconfirmed",
    "TASK-508 rename sin efecto: effect_unconfirmed cause",
  );
  check(
    String(stubErr(stubNoEffect).message).includes("sin efecto"),
    "TASK-508 rename sin efecto: message names the missing effect",
  );

  stubDispatch = {
    snapshot: renamedDoc,
    revision: "2:B",
    inverse: { type: "RenameEntity" },
  };
  const stubIncoherent = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubIncoherent.ok, false, "TASK-508 incoherent revision: never ok");
  eq(
    stubErr(stubIncoherent).cause,
    "malformed_dispatch_result",
    "TASK-508 incoherent revision: malformed cause (revision/snapshot mismatch)",
  );

  // No-op legítimo: entity already named "n" before, revision same.
  stubObservation = {
    status: "ok",
    snapshot: renamedDoc,
    revision: "1:A",
  };
  stubDispatch = {
    snapshot: renamedDoc,
    revision: "1:A",
    inverse: { type: "RenameEntity" },
  };
  const stubNoOp = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubNoOp.ok, false, "TASK-508 rename no-op: distinct from success");
  eq(
    stubErr(stubNoOp).cause,
    "effect_no_op",
    "TASK-508 rename no-op: effect_no_op cause",
  );
  // Indeterminado: already satisfied, revision unknown.
  stubDispatch = {
    snapshot: renamedDoc,
    revision: null,
    inverse: { type: "RenameEntity" },
  };
  const stubIndeterminate = await stubClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "n",
  });
  eq(stubIndeterminate.ok, false, "TASK-508 rename indeterminado: never ok");
  eq(
    stubErr(stubIndeterminate).cause,
    "effect_indeterminate",
    "TASK-508 rename indeterminado: effect_indeterminate cause",
  );
  // Restore a pre-state where "e" is still named E for the rest.
  stubObservation = {
    status: "ok",
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [
        {
          id: "e",
          name: "E",
          components: [
            { type_id: "Transform2D", values: { translation: { x: 0, y: 0 } } },
          ],
        },
      ],
    },
    revision: "1:A",
  };

  stubDispatch = {
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "other", name: "O", components: [] }],
    },
    revision: "2:A",
    inverse: { type: "CreateEntity" },
  };
  const stubCreateNoEffect = await stubClient.executeTool("entity.create", {
    name: "New",
  });
  eq(stubCreateNoEffect.ok, false, "TASK-508 create sin efecto: never ok");
  eq(
    stubErr(stubCreateNoEffect).cause,
    "effect_unconfirmed",
    "TASK-508 create sin efecto: effect_unconfirmed cause",
  );

  stubDispatch = {
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "e", name: "E", components: [] }],
    },
    revision: "2:A",
    inverse: { type: "DeleteEntity" },
  };
  const stubDeleteNoEffect = await stubClient.executeTool("entity.delete", {
    entity_id: "e",
  });
  eq(stubDeleteNoEffect.ok, false, "TASK-508 delete sin efecto: never ok");
  eq(
    stubErr(stubDeleteNoEffect).cause,
    "effect_unconfirmed",
    "TASK-508 delete sin efecto: effect_unconfirmed cause",
  );

  stubDispatch = {
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [{ id: "e", name: "E", components: [] }],
    },
    revision: "2:A",
    inverse: { type: "AddComponent" },
  };
  const stubAddNoEffect = await stubClient.executeTool("component.add", {
    entity_id: "e",
    type_id: "Sprite2D",
    values: {},
  });
  eq(stubAddNoEffect.ok, false, "TASK-508 add sin efecto: never ok");
  eq(
    stubErr(stubAddNoEffect).cause,
    "effect_unconfirmed",
    "TASK-508 add sin efecto: effect_unconfirmed cause",
  );

  stubDispatch = {
    snapshot: {
      version: "1",
      scene_id: "A",
      name: "A",
      entities: [
        {
          id: "e",
          name: "E",
          components: [
            { type_id: "Transform2D", values: { translation: { x: 0, y: 0 } } },
          ],
        },
      ],
    },
    revision: "2:A",
    inverse: { type: "SetComponentField" },
  };
  const stubSetNoEffect = await stubClient.executeTool("component.set_field", {
    entity_id: "e",
    type_id: "Transform2D",
    field_path: "translation.x",
    value: 9,
  });
  eq(stubSetNoEffect.ok, false, "TASK-508 set_field sin efecto: never ok");
  eq(
    stubErr(stubSetNoEffect).cause,
    "effect_unconfirmed",
    "TASK-508 set_field sin efecto: effect_unconfirmed cause",
  );
  stubAdapter.dispose();

  // TASK-508 frontier: the REAL gateway over a simulated bridge
  // whose dispatch_command answers malformed JSON (the audit
  // sonda fixtures) — rejected at the gateway, typed, before the
  // adapter ever sees a success shape.
  const frontierDoc = {
    version: "1",
    scene_id: "A",
    name: "A",
    entities: [{ id: "e", name: "Before", components: [] }],
  };
  let frontierRaw = "{}";
  const frontierGateway = createEditorGateway({
    dispatch_command: () => frontierRaw,
    get_scene_snapshot: () => JSON.stringify(frontierDoc),
    get_scene_revision: () => "1:A",
  });
  const frontierClient = new FakeModelContext();
  const frontierAdapter = createWebMcpAdapter({
    gateway: frontierGateway,
    modelContext: frontierClient,
  });
  eq(frontierAdapter.register(), true, "TASK-508 frontier: registration ok");
  for (const [raw, label] of [
    ["{}", "empty object"],
    ["null", "null"],
    ['"unrelated"', "bare string"],
  ] as const) {
    frontierRaw = raw;
    const r = await frontierClient.executeTool("entity.rename", {
      entity_id: "e",
      new_name: "After",
    });
    eq(r.ok, false, `TASK-508 frontier ${label}: never ok`);
    eq(
      (r.error as Record<string, unknown>).cause,
      "malformed_dispatch_result",
      `TASK-508 frontier ${label}: malformed_dispatch_result cause`,
    );
  }
  frontierRaw = JSON.stringify({
    snapshot: frontierDoc,
    inverse: { type: "Noop" },
  });
  const frontierNoEffect = await frontierClient.executeTool("entity.rename", {
    entity_id: "e",
    new_name: "After",
  });
  eq(
    frontierNoEffect.ok,
    false,
    "TASK-508 frontier snapshot sin efecto: never ok",
  );
  eq(
    (frontierNoEffect.error as Record<string, unknown>).cause,
    "effect_unconfirmed",
    "TASK-508 frontier snapshot sin efecto: effect_unconfirmed cause",
  );
  frontierAdapter.dispose();

  // dispose unregisters via AbortSignal; re-register is safe.
  adapter.dispose();
  eq(
    client.tools.size,
    0,
    "dispose: client tool registry empty (signal abort)",
  );
  eq(adapter.register(), true, "re-register after dispose: true");
  eq(client.tools.size, 47, "re-register after dispose: 47 tools again");
  const rediscovered = await client.executeTool("discover", {});
  eq(rediscovered.ok, true, "re-register: tools callable again");
  adapter.dispose();
  eq(client.tools.size, 0, "second dispose: registry empty again");

  // ── TASK-499: registration lifecycle isolated by generation ─────────────
  // Deferred-promise fake modelContext: `deferNext` makes the next
  // registerTool call return a promise the test settles by hand, so
  // late settlements of a superseded generation can be interleaved
  // deterministically with dispose/re-register.
  class DeferredModelContext implements ModelContextLike {
    readonly tools = new Map<string, WebMcpToolDescriptor>();
    readonly signals: AbortSignal[] = [];
    readonly deferred: Array<{
      resolve: () => void;
      reject: (error: unknown) => void;
    }> = [];
    registerCalls = 0;
    deferNext = false;
    failOnCall = -1;

    registerTool = (
      tool: WebMcpToolDescriptor,
      options?: WebMcpRegisterOptions,
    ): Promise<void> => {
      this.registerCalls += 1;
      if (this.registerCalls === this.failOnCall) {
        throw new Error("synchronous registration failure");
      }
      if (this.tools.has(tool.name)) {
        throw new Error(`Duplicate tool name: ${tool.name}`);
      }
      this.tools.set(tool.name, tool);
      const signal = options?.signal;
      if (signal) {
        this.signals.push(signal);
        signal.addEventListener(
          "abort",
          () => {
            if (this.tools.get(tool.name) === tool) {
              this.tools.delete(tool.name);
            }
          },
          { once: true },
        );
      }
      if (this.deferNext) {
        this.deferNext = false;
        return new Promise<void>((resolve, reject) => {
          this.deferred.push({
            resolve: () => resolve(undefined),
            reject: (error: unknown) => reject(error),
          });
        });
      }
      return Promise.resolve(undefined);
    };

    async executeTool(
      name: string,
      args: Record<string, unknown> = {},
    ): Promise<Record<string, unknown>> {
      const tool = this.tools.get(name);
      if (!tool) throw new Error(`tool not registered: ${name}`);
      const result = await tool.execute(args);
      const text = result.content
        .filter((part) => part.type === "text")
        .map((part) => part.text)
        .join("");
      return JSON.parse(text) as Record<string, unknown>;
    }
  }

  const flushMicrotasks = (): Promise<void> =>
    new Promise<void>((resolve) => setTimeout(resolve, 0));

  // A late rejection from a superseded generation must be discarded:
  // it cannot abort or unregister the current generation's tools.
  const deferredCtx = new DeferredModelContext();
  const genAdapter = createWebMcpAdapter({
    gateway,
    modelContext: deferredCtx,
  });
  deferredCtx.deferNext = true;
  eq(
    genAdapter.register(),
    true,
    "TASK-499: generation 1 register() accepted with a pending promise",
  );
  eq(
    deferredCtx.tools.size,
    47,
    "TASK-499: generation 1 tools present while its promise is pending",
  );
  eq(
    genAdapter.register(),
    true,
    "TASK-499: register() while pending is an idempotent no-op",
  );
  eq(
    deferredCtx.registerCalls,
    47,
    "TASK-499: pending re-register made no duplicate registrations",
  );
  genAdapter.dispose();
  eq(deferredCtx.tools.size, 0, "TASK-499: dispose empties generation 1");
  eq(genAdapter.register(), true, "TASK-499: generation 2 register() true");
  eq(deferredCtx.tools.size, 47, "TASK-499: generation 2 registers 47 tools");
  const gen2Signals = deferredCtx.signals.slice(47);
  deferredCtx.deferred[0].reject(
    new Error("late generation-1 registration failure"),
  );
  await flushMicrotasks();
  await flushMicrotasks();
  check(
    gen2Signals.every((signal) => !signal.aborted),
    "TASK-499: late rejection of a superseded generation does not abort current signals",
  );
  eq(
    deferredCtx.tools.size,
    47,
    "TASK-499: current generation tools survive a superseded rejection",
  );
  const gen2Discover = await deferredCtx.executeTool("discover", {});
  eq(
    gen2Discover.ok,
    true,
    "TASK-499: current generation tools still callable after superseded rejection",
  );

  // A late resolution of a superseded generation is likewise inert.
  genAdapter.dispose();
  deferredCtx.deferNext = true;
  eq(
    genAdapter.register(),
    true,
    "TASK-499: generation 3 register() accepted with a pending promise",
  );
  genAdapter.dispose();
  const signalsBeforeGen4 = deferredCtx.signals.length;
  eq(genAdapter.register(), true, "TASK-499: generation 4 register() true");
  eq(deferredCtx.tools.size, 47, "TASK-499: generation 4 registers 47 tools");
  const gen4Signals = deferredCtx.signals.slice(signalsBeforeGen4);
  deferredCtx.deferred[1].resolve();
  await flushMicrotasks();
  check(
    gen4Signals.every((signal) => !signal.aborted),
    "TASK-499: late resolution of a superseded generation leaves current signals intact",
  );
  eq(
    deferredCtx.tools.size,
    47,
    "TASK-499: current generation tools survive a superseded resolution",
  );
  genAdapter.dispose();

  // Failure of the CURRENT generation rolls back only that generation:
  // every handle it created is aborted, no ghost tools remain, and a
  // fresh register() starts a new generation.
  const failingCtx = new DeferredModelContext();
  const failingAdapter = createWebMcpAdapter({
    gateway,
    modelContext: failingCtx,
  });
  failingCtx.deferNext = true;
  eq(
    failingAdapter.register(),
    true,
    "TASK-499: current generation register() accepted while pending",
  );
  eq(
    failingCtx.tools.size,
    47,
    "TASK-499: tools present before the current generation failure",
  );
  failingCtx.deferred[0].reject(
    new Error("current generation registration failure"),
  );
  await flushMicrotasks();
  await flushMicrotasks();
  check(
    failingCtx.signals.every((signal) => signal.aborted),
    "TASK-499: current generation failure aborts all of its own signals",
  );
  eq(
    failingCtx.tools.size,
    0,
    "TASK-499: current generation failure leaves no ghost tools",
  );
  eq(
    failingAdapter.register(),
    true,
    "TASK-499: register() recovers after a current generation failure",
  );
  eq(
    failingCtx.tools.size,
    47,
    "TASK-499: recovered generation registers 47 tools",
  );
  const recovered = await failingCtx.executeTool("discover", {});
  eq(recovered.ok, true, "TASK-499: recovered tools are callable");
  failingAdapter.dispose();

  // Synchronous failure midway: partial registrations of that
  // generation are rolled back and the next register() recovers.
  const syncCtx = new DeferredModelContext();
  syncCtx.failOnCall = 5;
  const syncAdapter = createWebMcpAdapter({
    gateway,
    modelContext: syncCtx,
  });
  eq(
    syncAdapter.register(),
    false,
    "TASK-499: synchronous mid-registration failure returns false",
  );
  eq(
    syncCtx.tools.size,
    0,
    "TASK-499: synchronous failure leaves no partial tools",
  );
  syncCtx.failOnCall = -1;
  eq(
    syncAdapter.register(),
    true,
    "TASK-499: register() recovers after a synchronous failure",
  );
  eq(
    syncCtx.tools.size,
    47,
    "TASK-499: recovered generation registers 47 tools after synchronous failure",
  );
  syncAdapter.dispose();

  // ── TASK-509: scene.undo attribution probe (interleaved op) ─────
  // Characterization of the cross-attribution defect: the undo
  // runs and captures its own post-state, but delivery of its
  // result is deferred while ANOTHER mutation (a dispatcher
  // create) lands in between. The adapter must credit the undo's
  // OWN revision/snapshot — never the interleaved operation's.
  {
    const probeSession = makeFakeBridge();
    const probeGateway = createEditorGateway(probeSession.bridge);
    const probeClient = new FakeModelContext();
    const probeAdapter = createWebMcpAdapter({
      gateway: probeGateway,
      modelContext: probeClient,
      generateEntityId: () => "ent-probe",
    });
    eq(probeAdapter.register(), true, "TASK-509 probe: registration ok");

    // One real edit through the dispatcher (revision 1).
    const createdProbe = await probeClient.executeTool("entity.create", {
      name: "Probe",
    });
    eq(createdProbe.ok, true, "TASK-509 probe: setup create ok");
    const undoOwnRevision = "2:" + probeSession.doc.scene_id;

    // Defer DELIVERY of the undo result: the undo itself runs at
    // call time (capturing its post-state), but the promise only
    // resolves after the interleaved mutation below has landed.
    let releaseUndo: (() => void) | null = null;
    const undoGate = new Promise<void>((resolve) => {
      releaseUndo = resolve;
    });
    const realUndo = probeSession.bridge.undo!;
    const realUndoOperation = probeSession.bridge.undo_operation!;
    const deferredUndo = async (): Promise<string> => {
      const captured = await realUndo();
      await undoGate;
      return captured as string;
    };
    const deferredUndoOperation = async (): Promise<string> => {
      const captured = await realUndoOperation();
      await undoGate;
      return captured as string;
    };
    probeSession.bridge.undo = deferredUndo;
    probeSession.bridge.undo_operation = deferredUndoOperation;

    const undoPromise = probeClient.executeTool("scene.undo", {});
    // Let the undo call start (it runs synchronously in the fake,
    // then parks on the gate) before interleaving.
    await Promise.resolve();
    await Promise.resolve();
    const interleaved = await probeGateway.dispatchCommand({
      command: {
        type: "CreateEntity",
        id: "ent-interloper",
        name: "Interloper",
        components: [],
      },
      metadata: { authorship: "agent:webmcp", timestamp: 0 },
    });
    eq(
      interleaved.error,
      undefined,
      "TASK-509 probe: interleaved dispatch applied",
    );
    releaseUndo!();
    const undoneProbe = await undoPromise;

    eq(undoneProbe.ok, true, "TASK-509 probe: scene.undo ok");
    eq(
      undoneProbe.revision,
      undoOwnRevision,
      "TASK-509 probe: credited revision is the undo's OWN revision, not the interleaved create's",
    );
    eq(
      undoneProbe.entity_count,
      2,
      "TASK-509 probe: credited entity_count is the undo snapshot's (interloper absent)",
    );
    eq(
      undoneProbe.history,
      { size: 1, cursor: -1, can_undo: false, can_redo: true, dirty: true },
      "TASK-509 probe: credited log is the undo's OWN resulting log state",
    );
    probeAdapter.dispose();

    // TASK-509 probe 2: the DIAGNOSIS is attributed too — an undo
    // on empty history fails typed even when an interleaved
    // dispatch succeeds before the failure is delivered; the
    // interleaved success must not be credited as the undo.
    const emptySession = makeFakeBridge();
    const emptyGateway = createEditorGateway(emptySession.bridge);
    const emptyClient = new FakeModelContext();
    const emptyProbeAdapter = createWebMcpAdapter({
      gateway: emptyGateway,
      modelContext: emptyClient,
      generateEntityId: () => "ent-empty-probe",
    });
    eq(emptyProbeAdapter.register(), true, "TASK-509 probe2: registration ok");
    let releaseEmpty: (() => void) | null = null;
    const emptyGate = new Promise<void>((resolve) => {
      releaseEmpty = resolve;
    });
    const realUndoOperation2 = emptySession.bridge.undo_operation!;
    emptySession.bridge.undo_operation = async (): Promise<string> => {
      const captured = await realUndoOperation2();
      await emptyGate;
      return captured as string;
    };
    const emptyUndoPromise = emptyClient.executeTool("scene.undo", {});
    await Promise.resolve();
    await Promise.resolve();
    const interleaved2 = await emptyGateway.dispatchCommand({
      command: {
        type: "CreateEntity",
        id: "ent-interloper-2",
        name: "Interloper2",
        components: [],
      },
      metadata: { authorship: "agent:webmcp", timestamp: 0 },
    });
    eq(
      interleaved2.error,
      undefined,
      "TASK-509 probe2: interleaved dispatch applied",
    );
    releaseEmpty!();
    const emptyUndone = await emptyUndoPromise;
    eq(emptyUndone.ok, false, "TASK-509 probe2: empty undo is NOT ok");
    eq(
      (emptyUndone.error as Record<string, unknown>).cause,
      "nothing_to_undo",
      "TASK-509 probe2: typed cause is the undo's own empty-history diagnosis",
    );
    eq(
      (emptyUndone.error as Record<string, unknown>).applied,
      false,
      "TASK-509 probe2: nothing ran (applied=false, no retry credit)",
    );
    emptyProbeAdapter.dispose();

    // TASK-509 probe 3: legacy lane (bridge without the attributed
    // exports) credits the legacy call's OWN returned snapshot
    // with revision/log explicitly unknown — still never the
    // interleaved operation's state.
    const legacySession = makeFakeBridge();
    delete legacySession.bridge.undo_operation;
    delete legacySession.bridge.redo_operation;
    const legacyGateway = createEditorGateway(legacySession.bridge);
    const legacyResult = await legacyGateway.dispatchCommand({
      command: {
        type: "CreateEntity",
        id: "ent-legacy",
        name: "Legacy",
        components: [],
      },
      metadata: { authorship: "agent:webmcp", timestamp: 0 },
    });
    eq(legacyResult.error, undefined, "TASK-509 probe3: setup dispatch ok");
    const legacyUndo = await legacyGateway.undoScene();
    eq(legacyUndo.ok, true, "TASK-509 probe3: legacy undo ok");
    if (legacyUndo.ok) {
      eq(
        legacyUndo.revision,
        null,
        "TASK-509 probe3: legacy revision explicitly unknown (null)",
      );
      eq(
        legacyUndo.log,
        null,
        "TASK-509 probe3: legacy log explicitly unknown (null)",
      );
      eq(
        (legacyUndo.snapshot as { entities: unknown[] }).entities.length,
        2,
        "TASK-509 probe3: legacy snapshot is the undo's own returned document",
      );
    }
    const legacyRedoMissing = await legacyGateway.redoScene();
    eq(
      legacyRedoMissing.ok,
      true,
      "TASK-509 probe3: legacy redo (fake redo lane) ok after undo",
    );

    // TASK-509 probe 4: applied-but-unlanded stays distinct — the
    // operation DID run detached, so the failure carries
    // applied=true and the detached revision, never a bare error
    // text and never a success.
    const detachedGateway: WebMcpGatewayLike = {
      observeSceneSnapshot: async () => stubObservation,
      dispatchCommand: async () => stubDispatch,
      undoScene: async () => ({
        ok: false,
        op: "undo",
        error:
          "Focus write-back to session failed (contended); Undo WAS applied in the detached focus; detached scene and history preserved for restore_pending_detached_focus — do not repeat the Undo",
        code: "focus_not_restored",
        applied: true,
        revision: "7:A",
      }),
      bridge: {},
    };
    const detachedClient = new FakeModelContext();
    const detachedAdapter = createWebMcpAdapter({
      gateway: detachedGateway,
      modelContext: detachedClient,
    });
    eq(detachedAdapter.register(), true, "TASK-509 probe4: registration ok");
    const detachedUndone = await detachedClient.executeTool("scene.undo", {});
    eq(detachedUndone.ok, false, "TASK-509 probe4: applied-unlanded is NOT ok");
    eq(
      (detachedUndone.error as Record<string, unknown>).cause,
      "focus_not_restored",
      "TASK-509 probe4: typed cause preserved",
    );
    eq(
      (detachedUndone.error as Record<string, unknown>).applied,
      true,
      "TASK-509 probe4: applied=true distinguishes it from empty/never-ran",
    );
    eq(
      (detachedUndone.error as Record<string, unknown>).revision,
      "7:A",
      "TASK-509 probe4: detached revision rides the diagnosis",
    );
    detachedAdapter.dispose();
  }

  // ── TASK-628: runtime-session lane (host-backed only) ───────────
  // The page runs no simulation: without an injected runtime host
  // every runtime.* tool must answer the typed host_unavailable
  // block and execute nothing (never a simulated receipt). With a
  // host (declared fake seam below mirroring the RuntimeService
  // result shapes), the lectura→acción→espera→cancelación
  // recorrido rides the service receipts/revision/call-cost
  // verbatim. Real-host evidence: the sidecar integration test in
  // Rust (runtime_sidecar628) + the live probe; this node proof is
  // the regression pin for the adapter/fake seam.
  {
    // No-host adapter (built without runtimeHostExecutor;
    // `client` above was already disposed by the TASK-499
    // sections): blocked, typed, nothing executed.
    const noHostCtx = new FakeModelContext();
    const noHostAdapter = createWebMcpAdapter({
      gateway,
      modelContext: noHostCtx,
    });
    eq(noHostAdapter.register(), true, "628 no-host: adapter registers");
    const blocked = await noHostCtx.executeTool("runtime.launch", {
      path: "scenes/a.scene.json",
    });
    eq(blocked.ok, false, "628 no-host launch: ok:false (never simulated)");
    eq(
      (blocked.error as Record<string, unknown>).cause,
      "host_unavailable",
      "628 no-host launch: typed host_unavailable block",
    );
    eq(
      (blocked.error as Record<string, unknown>).code,
      "store_error",
      "628 no-host launch: compatible public code store_error",
    );
    const blockedNoArgs = await noHostCtx.executeTool("runtime.step", {});
    eq(
      (blockedNoArgs.error as Record<string, unknown>).code,
      "invalid_input",
      "628 no-host step: argument validation precedes the host block",
    );

    // Fake host executor: minimal in-memory session mirroring the
    // RuntimeService result shapes (revision, receipt, call_cost).
    const fakeCalls: string[] = [];
    let fakeTick = 0;
    let fakeRevision = 0;
    let fakeOpen = false;
    const fakeSnapshot = () => ({
      session_id: "runtime-1",
      session_kind: "headless",
      level: "scenes/a.scene.json",
      tick_count: fakeTick,
      revision: fakeRevision,
      paused: false,
      focus_entity: "Player",
      call_cost: { calls: fakeCalls.length, ticks_executed: fakeTick },
      valid_actions: ["runtime.inspect", "runtime.step", "runtime.tape"],
    });
    const fakeHost: WebMcpRuntimeHostExecutor = {
      isConnected: () => true,
      async dispatch(
        method: string,
        params: Record<string, unknown>,
      ): Promise<WebMcpRuntimeDispatchResult> {
        fakeCalls.push(method);
        if (method === "runtime.launch") {
          fakeOpen = true;
          return {
            ok: true,
            result: {
              session_id: "runtime-1",
              session_kind: "headless",
              revision: 0,
              entity_count: 1,
              snapshot: fakeSnapshot(),
            },
          };
        }
        if (!fakeOpen) {
          return {
            ok: false,
            error: {
              code: "not_found",
              message: "runtime session not found: runtime-1",
            },
          };
        }
        if (method === "runtime.inspect") {
          return { ok: true, result: fakeSnapshot() };
        }
        if (method === "runtime.step") {
          const ticks = typeof params.ticks === "number" ? params.ticks : 1;
          fakeTick += ticks;
          fakeRevision += 1;
          return {
            ok: true,
            result: {
              snapshot: fakeSnapshot(),
              revision: fakeRevision,
              receipt: {
                action: "runtime.step",
                revision: fakeRevision,
                tick_count: fakeTick,
              },
            },
          };
        }
        if (method === "runtime.tape") {
          const tape = params.tape as unknown[];
          fakeTick += tape.length;
          fakeRevision += 1;
          return {
            ok: true,
            result: {
              ticks_requested: tape.length,
              ticks_executed: tape.length,
              event_found: false,
              timed_out: false,
              snapshot: fakeSnapshot(),
              revision: fakeRevision,
              receipt: {
                action: "runtime.tape",
                revision: fakeRevision,
                tick_count: fakeTick,
              },
            },
          };
        }
        if (method === "runtime.batch") {
          const ops = params.ops as Array<Record<string, unknown>>;
          fakeRevision += 1;
          return {
            ok: true,
            result: {
              session_id: "runtime-1",
              ops_requested: ops.length,
              ops_executed: ops.length,
              results: ops.map((op) => ({
                method: String(op.method),
                ok: true,
                result: {},
              })),
              cancelled: false,
              budget_exceeded: false,
              error: null,
              cost: { calls: ops.length, ticks_executed: 0 },
              revision: fakeRevision,
              receipt: {
                action: "runtime.batch",
                revision: fakeRevision,
                tick_count: fakeTick,
              },
            },
          };
        }
        if (method === "runtime.cancel") {
          return {
            ok: true,
            result: { session_id: "runtime-1", cancel_requested: true },
          };
        }
        if (method === "runtime.close") {
          fakeOpen = false;
          return {
            ok: true,
            result: { session_id: "runtime-1", closed: true },
          };
        }
        return {
          ok: false,
          error: {
            code: "invalid_input",
            message: `unknown method: ${method}`,
          },
        };
      },
      async cancel(): Promise<void> {},
      async revoke(): Promise<void> {},
    };
    const runtimeCtx = new FakeModelContext();
    const runtimeAdapter = createWebMcpAdapter({
      gateway,
      modelContext: runtimeCtx,
      runtimeHostExecutor: fakeHost,
    });
    eq(runtimeAdapter.register(), true, "628 host: adapter registers");
    check(
      runtimeCtx.tools.has("runtime.batch"),
      "628 host: runtime.batch announced from the derived catalog",
    );
    const launched = await runtimeCtx.executeTool("runtime.launch", {
      path: "scenes/a.scene.json",
    });
    eq(launched.ok, true, "628 launch: ok via linked host");
    eq(launched.session_id, "runtime-1", "628 launch: session_id rides result");
    const inspected = await runtimeCtx.executeTool("runtime.inspect", {
      session_id: "runtime-1",
    });
    eq(inspected.focus_entity, "Player", "628 inspect: focus_entity reported");
    eq(inspected.revision, 0, "628 inspect: initial revision 0");
    const stepped = await runtimeCtx.executeTool("runtime.step", {
      session_id: "runtime-1",
      ticks: 2,
      input: { right: true },
    });
    eq(stepped.ok, true, "628 step (acción): ok");
    eq(
      (stepped.receipt as Record<string, unknown>).revision,
      1,
      "628 step: service receipt revision rides verbatim",
    );
    const waited = await runtimeCtx.executeTool("runtime.tape", {
      session_id: "runtime-1",
      tape: [{}, {}, {}],
      wait_for_kind: "grounded",
      max_ticks: 3,
    });
    eq(waited.ok, true, "628 tape (espera): ok");
    eq(waited.ticks_executed, 3, "628 tape: bounded ticks executed");
    const batched = await runtimeCtx.executeTool("runtime.batch", {
      session_id: "runtime-1",
      ops: [
        { method: "runtime.inspect" },
        { method: "runtime.step", params: { ticks: 1 } },
      ],
    });
    eq(batched.ok, true, "628 batch: ok");
    eq(
      (batched.cost as Record<string, unknown>).calls,
      2,
      "628 batch: cost{calls} rides the result",
    );
    const cancelledCall = await runtimeCtx.executeTool("runtime.cancel", {
      session_id: "runtime-1",
    });
    eq(cancelledCall.cancel_requested, true, "628 cancel: cancel_requested");
    // After cancel the user recovers focus: the session is still
    // inspectable, revision and focus intact (no silent loss).
    const afterCancel = await runtimeCtx.executeTool("runtime.inspect", {
      session_id: "runtime-1",
    });
    eq(afterCancel.ok, true, "628 post-cancel inspect: session alive");
    eq(afterCancel.focus_entity, "Player", "628 post-cancel: focus recovered");
    eq(afterCancel.revision, 3, "628 post-cancel: revision preserved");
    check(
      typeof afterCancel.call_cost === "object" &&
        afterCancel.call_cost !== null,
      "628 post-cancel: call_cost saved on the session",
    );
    const callsBeforeBadTape = fakeCalls.length;
    const badTape = await runtimeCtx.executeTool("runtime.tape", {
      session_id: "runtime-1",
    });
    eq(
      (badTape.error as Record<string, unknown>).code,
      "invalid_input",
      "628 bad tape: invalid_input before any host call",
    );
    eq(
      fakeCalls.length,
      callsBeforeBadTape,
      "628 bad tape: host received nothing",
    );
    const closed = await runtimeCtx.executeTool("runtime.close", {
      session_id: "runtime-1",
    });
    eq(closed.closed, true, "628 close: closed");
    const gone = await runtimeCtx.executeTool("runtime.inspect", {
      session_id: "runtime-1",
    });
    eq(
      (gone.error as Record<string, unknown>).cause,
      "not_found",
      "628 post-close inspect: service not_found cause verbatim",
    );
  }

  // ── TASK-589: session build lane over a fake project source ─────
  // Real planner/package builder (TASK-586 code); the project
  // source and the download trigger are fakes, and the host
  // executor below is a declared fake seam (no Studio link exists
  // in this page today) — real-browser CDP evidence remains
  // webmcp-real-session.spec.ts, NOT_RUN without Chrome 151.
  {
    const enc589 = new TextEncoder();
    const scene589 = (id: string, name: string, marker: string): string =>
      JSON.stringify({
        version: "0.1",
        scene_id: id,
        name,
        entities: [{ id: marker, components: [] }],
      });
    const files589 = new Map<string, Uint8Array>([
      [
        "project.json",
        enc589.encode(
          JSON.stringify({
            version: "1.0",
            name: "webmcp589",
            scenes: ["Alpha", "Beta"],
            active_scene: "Alpha",
          }),
        ),
      ],
      [
        "scenes/Alpha.scene.json",
        enc589.encode(scene589("id-alpha", "Alpha", "a1")),
      ],
      [
        "scenes/Beta.scene.json",
        enc589.encode(scene589("id-beta", "Beta", "b1")),
      ],
    ]);
    const source589: BuildExportSource = {
      listTree: async () => [...files589.keys()],
      loadBinary: async (p) => {
        const hit = files589.get(p);
        if (!hit) throw new Error(`fake source589: no such file ${p}`);
        return hit;
      },
    };
    const downloads589: BuildExportPackage[] = [];
    const session589 = createWebMcpBuildSession({
      source: source589,
      downloadPackage: (pkg) => {
        downloads589.push(pkg);
      },
      generateOperationId: (() => {
        let n = 0;
        return () => `op-589-${++n}`;
      })(),
    });
    const buildCtx = new FakeModelContext();
    const buildAdapter = createWebMcpAdapter({
      gateway,
      modelContext: buildCtx,
      buildSession: session589,
    });
    eq(
      buildAdapter.register(),
      true,
      "589: adapter with build session registers",
    );
    check(
      !buildCtx.tools.has("build.execute"),
      "589: build.execute NOT announced without a linked host (effective ops only)",
    );
    const plan589 = await buildCtx.executeTool("build.plan", {});
    eq(plan589.ok, true, "589 plan: ok without any host");
    eq(plan589.executed, false, "589 plan: never claims execution");
    eq(plan589.phase, "planned", "589 plan: phase planned");
    const identity589 = plan589.identity as Record<string, unknown>;
    eq(
      identity589.project_name,
      "webmcp589",
      "589 plan: identity project_name",
    );
    check(
      typeof identity589.revision === "string" &&
        (identity589.revision as string).length === 64,
      "589 plan: identity revision is the plan fingerprint",
    );
    eq(
      (plan589.plan as Record<string, unknown>).file_count,
      3,
      "589 plan: collected file count",
    );
    const describe589 = await buildCtx.executeTool("describe", {
      id: "build.plan",
    });
    eq(describe589.ok, true, "589 describe build.plan: ok");
    eq(describe589.session_only, true, "589 describe: marked session_only");
    const describeExec = await buildCtx.executeTool("describe", {
      id: "build.execute",
    });
    eq(
      describeExec.ok,
      false,
      "589 describe build.execute: absent without host",
    );
    eq(
      (describeExec.error as Record<string, unknown>).code,
      "not_found",
      "589 describe build.execute: not_found",
    );

    // Two separate confirmations, checked before any work.
    const noDest = await buildCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589",
    });
    eq(noDest.ok, false, "589 prepare no confirm_destination: refused");
    eq(
      (noDest.error as Record<string, unknown>).cause,
      "confirmation_required",
      "589 prepare: typed confirmation_required cause",
    );
    check(
      String((noDest.error as Record<string, unknown>).message).includes(
        "destination not confirmed",
      ),
      "589 prepare: message names the missing destination confirmation",
    );
    const noExec = await buildCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589",
      confirm_destination: true,
    });
    eq(noExec.ok, false, "589 prepare destination-only confirm: refused");
    check(
      String((noExec.error as Record<string, unknown>).message).includes(
        "execution not confirmed",
      ),
      "589 prepare: execution confirmation is a separate authorization",
    );
    eq(downloads589.length, 0, "589 prepare refused: nothing downloaded");

    const conflict589 = await buildCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: "0".repeat(64),
    });
    eq(conflict589.ok, false, "589 prepare stale expected_revision: refused");
    eq(
      (conflict589.error as Record<string, unknown>).cause,
      "revision_conflict",
      "589 prepare: typed revision_conflict",
    );
    const overlap589 = await buildCtx.executeTool("build.prepare", {
      destination: "scenes",
      confirm_destination: true,
      confirm_execution: true,
    });
    eq(overlap589.ok, false, "589 prepare overlapping destination: refused");
    eq(
      (overlap589.error as Record<string, unknown>).cause,
      "destination_exists",
      "589 prepare: destination guard cause",
    );

    const prepared589 = await buildCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: identity589.revision,
    });
    eq(
      prepared589.ok,
      true,
      `589 prepare: ok (${JSON.stringify(prepared589)})`,
    );
    eq(prepared589.phase, "prepared", "589 prepare: phase prepared, not built");
    eq(
      prepared589.executed,
      false,
      "589 prepare: executed stays false in browser",
    );
    eq(
      prepared589.native_build_executed,
      false,
      "589 prepare: native_build_executed false (data produced, no build ran)",
    );
    check(
      typeof prepared589.package_sha256 === "string" &&
        (prepared589.package_sha256 as string).length === 64,
      "589 prepare: package sha256 reported",
    );
    check(
      String((prepared589.commands as Record<string, unknown>).build).includes(
        "--out",
      ),
      "589 prepare: exact native commands ride the result",
    );
    eq(downloads589.length, 1, "589 prepare: package download triggered once");
    eq(
      (prepared589.identity as Record<string, unknown>).revision,
      identity589.revision,
      "589 prepare: identity revision matches the plan",
    );
    const status589 = await buildCtx.executeTool("build.status", {
      operation_id: prepared589.operation_id,
    });
    eq(status589.phase, "prepared", "589 status: prepared operation readable");
    eq(
      (status589.identity as Record<string, unknown>).project_name,
      "webmcp589",
      "589 status: identity rides the result",
    );
    const statusMissing = await buildCtx.executeTool("build.status", {
      operation_id: "op-nope",
    });
    eq(statusMissing.ok, false, "589 status unknown id: refused");
    eq(
      (statusMissing.error as Record<string, unknown>).code,
      "not_found",
      "589 status unknown id: not_found",
    );
    const verified589 = await buildCtx.executeTool("build.verify", {});
    eq(verified589.ok, true, "589 verify: prepared package matches session");
    eq(verified589.phase, "verified", "589 verify: phase verified");
    eq(verified589.executed, false, "589 verify: still no execution claim");
    files589.set(
      "scenes/Beta.scene.json",
      enc589.encode(scene589("id-beta", "Beta", "b2-moved")),
    );
    const stale589 = await buildCtx.executeTool("build.verify", {});
    eq(stale589.ok, false, "589 verify after project change: refused");
    eq(
      (stale589.error as Record<string, unknown>).cause,
      "revision_conflict",
      "589 verify after project change: revision_conflict",
    );
    buildAdapter.dispose();
  }

  // ── TASK-589: cancel in-flight, revoke, host-linked execute ─────
  {
    const enc589b = new TextEncoder();
    const files589b = new Map<string, Uint8Array>([
      [
        "project.json",
        enc589b.encode(
          JSON.stringify({
            version: "1.0",
            name: "webmcp589b",
            scenes: ["Alpha"],
            active_scene: "Alpha",
          }),
        ),
      ],
      [
        "scenes/Alpha.scene.json",
        enc589b.encode(
          JSON.stringify({
            version: "0.1",
            scene_id: "id-a",
            name: "Alpha",
            entities: [],
          }),
        ),
      ],
    ]);
    const source589b: BuildExportSource = {
      listTree: async () => [...files589b.keys()],
      loadBinary: async (p) => {
        const hit = files589b.get(p);
        if (!hit) throw new Error(`fake source589b: no such file ${p}`);
        return hit;
      },
    };
    const sleep589 = (ms: number): Promise<void> =>
      new Promise((resolve) => setTimeout(resolve, ms));

    // Cancel a slow in-flight preparation: nothing downloads.
    const downloads589b: BuildExportPackage[] = [];
    const slowSession = createWebMcpBuildSession({
      source: source589b,
      phaseDelayMs: 80,
      downloadPackage: (pkg) => {
        downloads589b.push(pkg);
      },
    });
    const slowCtx = new FakeModelContext();
    const slowAdapter = createWebMcpAdapter({
      gateway,
      modelContext: slowCtx,
      buildSession: slowSession,
    });
    slowAdapter.register();
    const slowPrepare = slowCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589b",
      confirm_destination: true,
      confirm_execution: true,
    });
    let slowOpId: string | null = null;
    for (let attempt = 0; attempt < 200 && slowOpId === null; attempt++) {
      const st = await slowCtx.executeTool("build.status", {});
      if (typeof st.operation_id === "string") slowOpId = st.operation_id;
      else await sleep589(10);
    }
    check(
      slowOpId !== null,
      "589 cancel: in-flight operation became visible in status",
    );
    const cancelling = await slowCtx.executeTool("build.cancel", {
      operation_id: slowOpId,
    });
    eq(cancelling.ok, true, "589 cancel: ok");
    eq(cancelling.cancelled, true, "589 cancel: cancellation requested");
    const slowResult = await slowPrepare;
    eq(slowResult.ok, false, "589 cancel: preparation does not succeed");
    eq(
      (slowResult.error as Record<string, unknown>).cause,
      "cancelled",
      "589 cancel: typed cancelled cause",
    );
    eq(downloads589b.length, 0, "589 cancel: nothing downloaded");
    const slowStatus = await slowCtx.executeTool("build.status", {});
    eq(slowStatus.phase, "cancelled", "589 cancel: status settles cancelled");
    slowAdapter.dispose();

    // Revocation: read-only plan survives, prepare is refused.
    const revokeSession = createWebMcpBuildSession({
      source: source589b,
      downloadPackage: () => {},
    });
    const revokeCtx = new FakeModelContext();
    const revokeAdapter = createWebMcpAdapter({
      gateway,
      modelContext: revokeCtx,
      buildSession: revokeSession,
    });
    revokeAdapter.register();
    revokeSession.revoke();
    const afterRevokePlan = await revokeCtx.executeTool("build.plan", {});
    eq(afterRevokePlan.ok, true, "589 revoke: local plan (read) still works");
    const afterRevoke = await revokeCtx.executeTool("build.prepare", {
      destination: "dist/games/webmcp589b",
      confirm_destination: true,
      confirm_execution: true,
    });
    eq(afterRevoke.ok, false, "589 revoke: prepare refused after revocation");
    eq(
      (afterRevoke.error as Record<string, unknown>).cause,
      "consent_revoked",
      "589 revoke: typed consent_revoked cause",
    );
    eq(
      (afterRevoke.error as Record<string, unknown>).code,
      "store_error",
      "589 revoke: store_error public code (session state, not caller blame)",
    );
    revokeAdapter.dispose();

    // Host-linked execution through a declared fake executor seam.
    let hostConnected589 = true;
    let hostCalls589 = 0;
    let hostLastRequest: WebMcpHostBuildRequest | null = null;
    const fakeHost: WebMcpHostBuildExecutor = {
      isConnected: () => hostConnected589,
      execute: async (request) => {
        hostCalls589 += 1;
        hostLastRequest = request;
        request.onProgress({ phase: "building", percent: 50, label: "pack" });
        return {
          ok: true,
          phase: "built",
          identity: { build_id: "f".repeat(64) },
        };
      },
    };
    const hostSession = createWebMcpBuildSession({
      source: source589b,
      hostExecutor: fakeHost,
    });
    const hostCtx = new FakeModelContext();
    const hostAdapter = createWebMcpAdapter({
      gateway,
      modelContext: hostCtx,
      buildSession: hostSession,
    });
    hostAdapter.register();
    check(
      hostCtx.tools.has("build.execute"),
      "589 host: build.execute announced when a host is linked",
    );
    const hostNoConfirm = await hostCtx.executeTool("build.execute", {
      destination: "dist/games/webmcp589b",
    });
    eq(
      hostNoConfirm.ok,
      false,
      "589 host execute without confirmations: refused",
    );
    eq(hostCalls589, 0, "589 host execute refused: host executor never called");
    const hostPlan = await hostCtx.executeTool("build.plan", {});
    const hostRevision = (hostPlan.identity as Record<string, unknown>)
      .revision;
    const hostBuilt = await hostCtx.executeTool("build.execute", {
      destination: "dist/games/webmcp589b",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: hostRevision,
    });
    eq(
      hostBuilt.ok,
      true,
      `589 host execute: ok (${JSON.stringify(hostBuilt)})`,
    );
    eq(hostBuilt.executed, true, "589 host execute: host attests execution");
    eq(
      hostBuilt.phase,
      "built",
      "589 host execute: host phase rides the result",
    );
    eq(hostCalls589, 1, "589 host execute: host called once");
    eq(
      (hostBuilt.identity as Record<string, unknown>).build_id,
      "f".repeat(64),
      "589 host execute: host build_id merged into identity",
    );
    eq(
      (hostBuilt.identity as Record<string, unknown>).revision,
      hostRevision,
      "589 host execute: session revision preserved in identity",
    );
    eq(
      (hostLastRequest as WebMcpHostBuildRequest | null)?.expectedRevision,
      hostRevision,
      "589 host execute: expected revision bound to the host request",
    );
    const hostStatus = await hostCtx.executeTool("build.status", {
      operation_id: hostBuilt.operation_id,
    });
    eq(
      hostStatus.phase,
      "built",
      "589 host status: host progress/phase visible",
    );
    eq(hostStatus.host_connected, true, "589 host status: link state reported");
    hostConnected589 = false;
    const hostGone = await hostCtx.executeTool("build.execute", {
      destination: "dist/games/webmcp589b",
      confirm_destination: true,
      confirm_execution: true,
    });
    eq(hostGone.ok, false, "589 host disconnected: refused");
    eq(
      (hostGone.error as Record<string, unknown>).cause,
      "host_disconnected",
      "589 host disconnected: typed cause",
    );
    eq(hostCalls589, 1, "589 host disconnected: no further host call");
    hostAdapter.dispose();
  }

  // ── TASK-601 (L17-04 R22): never deliver/verify another revision ──
  // Characterization of the R17 stale defect: the session kept
  // quoting the revision it had cached (lastPlan / last prepared
  // package) after the project moved. Each case below mutates the
  // fake source between the plan and the response and requires
  // either the NEW revision (coherent single snapshot) or a typed
  // `revision_conflict` — never fields mixed across revisions.
  {
    const enc601 = new TextEncoder();
    const scene601 = (id: string, name: string, marker: string): string =>
      JSON.stringify({
        version: "0.1",
        scene_id: id,
        name,
        entities: [{ id: marker, components: [] }],
      });
    const betaV1 = scene601("id-beta601", "Beta", "b1-601");
    const betaV2 = scene601("id-beta601", "Beta", "b2-stable601");
    const betaV3 = scene601("id-beta601", "Beta", "b3-midbuild601");
    const betaV4 = scene601("id-beta601", "Beta", "b4-settled601");
    const betaV5 = scene601("id-beta601", "Beta", "b5-idle601");
    const project601 = (name: string): string =>
      JSON.stringify({
        version: "1.0",
        name,
        scenes: ["Alpha", "Beta"],
        active_scene: "Alpha",
      });
    const revisionOf = (payload: Record<string, unknown>): string =>
      (payload.identity as Record<string, unknown>).revision as string;
    const planFingerprintOf = (payload: Record<string, unknown>): string =>
      (payload.plan as Record<string, unknown>).fingerprint as string;
    const betaShaOf = (payload: Record<string, unknown>): unknown =>
      (
        (payload.plan as Record<string, unknown>).scenes as Array<
          Record<string, unknown>
        >
      ).find((s) => s.path === "scenes/Beta.scene.json")?.sha256;
    const errorOf = (
      payload: Record<string, unknown>,
    ): Record<string, unknown> => payload.error as Record<string, unknown>;

    // Mutable source: when armed, the 2nd post-arm project.json
    // load swaps Beta to v3. Since TASK-606 prepare packs its
    // single request capture (1st load) with no second collect,
    // the 2nd load is exactly the builder's verify re-collect —
    // the conserved TASK-601 final drift check (mid-build
    // mutation); the pinned/changed check catches the drift.
    const files601 = new Map<string, Uint8Array>([
      ["project.json", enc601.encode(project601("webmcp601"))],
      [
        "scenes/Alpha.scene.json",
        enc601.encode(scene601("id-alpha601", "Alpha", "a1-601")),
      ],
      ["scenes/Beta.scene.json", enc601.encode(betaV1)],
    ]);
    let arm601 = false;
    let projectLoads601 = 0;
    const source601: BuildExportSource = {
      listTree: async () => [...files601.keys()],
      loadBinary: async (p) => {
        if (arm601 && p === "project.json") {
          projectLoads601 += 1;
          if (projectLoads601 === 2) {
            files601.set("scenes/Beta.scene.json", enc601.encode(betaV3));
          }
        }
        const hit = files601.get(p);
        if (!hit) throw new Error(`fake source601: no such file ${p}`);
        return hit;
      },
    };
    const downloads601: BuildExportPackage[] = [];
    let op601 = 0;
    const session601 = createWebMcpBuildSession({
      source: source601,
      downloadPackage: (pkg) => {
        downloads601.push(pkg);
      },
      generateOperationId: () => `op-601-${++op601}`,
    });
    const ctx601 = new FakeModelContext();
    const adapter601 = createWebMcpAdapter({
      gateway,
      modelContext: ctx601,
      buildSession: session601,
    });
    eq(adapter601.register(), true, "601: adapter registers");

    // Stable mutation -> plan returns the NEW coherent revision.
    const plan601a = await ctx601.executeTool("build.plan", {});
    const rev601a = revisionOf(plan601a);
    files601.set("scenes/Beta.scene.json", enc601.encode(betaV2));
    const plan601b = await ctx601.executeTool("build.plan", {});
    const rev601b = revisionOf(plan601b);
    check(
      rev601b !== rev601a,
      "601 plan after mutation: new revision returned, not the stale one",
    );
    eq(
      rev601b,
      planFingerprintOf(plan601b),
      "601 plan: identity revision == plan fingerprint (one snapshot)",
    );
    eq(
      betaShaOf(plan601b),
      await sha256Hex(enc601.encode(betaV2)),
      "601 plan: Beta sha is the mutated file's sha (same snapshot)",
    );
    eq(
      rev601b,
      (await planBuildExport(source601)).fingerprint,
      "601 plan: fingerprint equals direct planner fingerprint of current source",
    );

    // AC2: pinned prepare, mutation during prepare -> conflict, 0 downloads.
    arm601 = true;
    projectLoads601 = 0;
    const midBuild601 = await ctx601.executeTool("build.prepare", {
      destination: "dist/games/webmcp601",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: rev601b,
    });
    arm601 = false;
    eq(
      midBuild601.ok,
      false,
      "601 prepare pinned + mid-build mutation: refused",
    );
    eq(
      errorOf(midBuild601).cause,
      "revision_conflict",
      "601 prepare: typed revision_conflict",
    );
    eq(downloads601.length, 0, "601 prepare conflict: zero downloads");

    // AC1: explicit unknown id errors; omitted id keeps documented fallback.
    eq(
      downloads601.length,
      0,
      "601 setup: still no download before stable prepare",
    );
    const plan601c = await ctx601.executeTool("build.plan", {});
    const prepared601 = await ctx601.executeTool("build.prepare", {
      destination: "dist/games/webmcp601",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: revisionOf(plan601c),
    });
    eq(prepared601.ok, true, "601 prepare stable pinned: ok");
    eq(downloads601.length, 1, "601 prepare stable: one download");
    const verifyUnknown601 = await ctx601.executeTool("build.verify", {
      operation_id: "op-601-nope",
    });
    eq(
      verifyUnknown601.ok,
      false,
      "601 verify explicit unknown id: refused (last not reused)",
    );
    eq(
      errorOf(verifyUnknown601).code,
      "not_found",
      "601 verify unknown id: not_found",
    );
    const verifyOmitted601 = await ctx601.executeTool("build.verify", {});
    eq(
      verifyOmitted601.ok,
      true,
      "601 verify omitted id: documented fallback preserved",
    );
    const cancelUnknown601 = await ctx601.executeTool("build.cancel", {
      operation_id: "op-601-nope",
    });
    eq(cancelUnknown601.ok, false, "601 cancel explicit unknown id: refused");
    eq(
      errorOf(cancelUnknown601).code,
      "not_found",
      "601 cancel unknown id: not_found",
    );
    const statusAfter601 = await ctx601.executeTool("build.status", {
      operation_id: prepared601.operation_id,
    });
    eq(
      statusAfter601.phase,
      "prepared",
      "601 bogus cancel did not touch the real operation",
    );

    // Idle status is a current-revision read, not the lastPlan cache.
    const idleSession601 = createWebMcpBuildSession({
      source: source601,
      downloadPackage: () => {},
    });
    const idleCtx601 = new FakeModelContext();
    const idleAdapter601 = createWebMcpAdapter({
      gateway,
      modelContext: idleCtx601,
      buildSession: idleSession601,
    });
    idleAdapter601.register();
    await idleCtx601.executeTool("build.plan", {});
    files601.set("scenes/Beta.scene.json", enc601.encode(betaV5));
    const idleStatus601 = await idleCtx601.executeTool("build.status", {});
    eq(
      revisionOf(idleStatus601),
      (await planBuildExport(source601)).fingerprint,
      "601 idle status after mutation: current revision, not cached lastPlan",
    );
    idleAdapter601.dispose();

    // Phantom guard: a mutation landing mid-collect (all files swap
    // after project.json was read) never yields a mixed plan.
    const project601pB = project601("webmcp601p2");
    const alpha601B = scene601("id-alpha601", "Alpha", "a2-moved601");
    const files601p = new Map<string, Uint8Array>([
      ["project.json", enc601.encode(project601("webmcp601p"))],
      [
        "scenes/Alpha.scene.json",
        enc601.encode(scene601("id-alpha601", "Alpha", "a1-601")),
      ],
      ["scenes/Beta.scene.json", enc601.encode(betaV1)],
    ]);
    let phantomArmed601 = false;
    let phantomDone601 = false;
    const source601p: BuildExportSource = {
      listTree: async () => [...files601p.keys()],
      loadBinary: async (p) => {
        const hit = files601p.get(p);
        if (!hit) throw new Error(`fake source601p: no such file ${p}`);
        if (
          phantomArmed601 &&
          !phantomDone601 &&
          p === "scenes/Alpha.scene.json"
        ) {
          phantomDone601 = true;
          files601p.set("project.json", enc601.encode(project601pB));
          files601p.set("scenes/Alpha.scene.json", enc601.encode(alpha601B));
          files601p.set("scenes/Beta.scene.json", enc601.encode(betaV4));
        }
        return hit;
      },
    };
    const phantomSession601 = createWebMcpBuildSession({
      source: source601p,
      downloadPackage: () => {},
    });
    phantomArmed601 = true;
    const phantomPlan601 = await phantomSession601.plan({});
    const phantomExpected601 = await planBuildExport(source601p);
    eq(
      revisionOf(phantomPlan601),
      phantomExpected601.fingerprint,
      "601 plan mid-collect mutation: settled revision, never phantom mix",
    );
    eq(
      betaShaOf(phantomPlan601),
      await sha256Hex(enc601.encode(betaV4)),
      "601 phantom guard: Beta sha is the settled file's sha",
    );
    eq(
      (phantomPlan601.identity as Record<string, unknown>).project_name,
      "webmcp601p2",
      "601 phantom guard: identity names the settled project",
    );

    // AC3: without a host, execution is refused typed, never offered.
    let noHostCause601 = "";
    try {
      await phantomSession601.execute({
        destination: "dist/games/webmcp601p",
        confirm_destination: true,
        confirm_execution: true,
      });
    } catch (error) {
      noHostCause601 = String((error as { cause?: unknown }).cause ?? "");
    }
    eq(
      noHostCause601,
      "host_unavailable",
      "601 execute without host: typed host_unavailable",
    );

    // AC3: two identical preparations give identical bytes.
    const detDownloads601: BuildExportPackage[] = [];
    const detSession601 = createWebMcpBuildSession({
      source: source601p,
      downloadPackage: (pkg) => {
        detDownloads601.push(pkg);
      },
    });
    const detRevision601 = revisionOf(await detSession601.plan({}));
    const detArgs601 = {
      destination: "dist/games/webmcp601p",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: detRevision601,
    };
    const det1 = await detSession601.prepare({ ...detArgs601 });
    const det2 = await detSession601.prepare({ ...detArgs601 });
    eq(det1.ok, true, "601 determinism: first prepare ok");
    eq(det2.ok, true, "601 determinism: second prepare ok");
    eq(detDownloads601.length, 2, "601 determinism: two downloads");
    eq(
      detDownloads601[0].packageSha256,
      detDownloads601[1].packageSha256,
      "601 determinism: identical package sha256",
    );
    eq(
      Array.from(detDownloads601[0].zipBytes),
      Array.from(detDownloads601[1].zipBytes),
      "601 determinism: identical zip bytes",
    );

    // Host execution drifting mid-build is likewise not presented as success.
    const files601h = new Map<string, Uint8Array>([
      ["project.json", enc601.encode(project601("webmcp601h"))],
      [
        "scenes/Alpha.scene.json",
        enc601.encode(scene601("id-alpha601", "Alpha", "a1-601")),
      ],
      ["scenes/Beta.scene.json", enc601.encode(betaV1)],
    ]);
    const source601h: BuildExportSource = {
      listTree: async () => [...files601h.keys()],
      loadBinary: async (p) => {
        const hit = files601h.get(p);
        if (!hit) throw new Error(`fake source601h: no such file ${p}`);
        return hit;
      },
    };
    const host601: WebMcpHostBuildExecutor = {
      isConnected: () => true,
      execute: async (request) => {
        files601h.set("scenes/Beta.scene.json", enc601.encode(betaV2));
        request.onProgress({ phase: "building", percent: 50 });
        return {
          ok: true,
          phase: "built",
          identity: { build_id: "e".repeat(64) },
        };
      },
    };
    const hostSession601 = createWebMcpBuildSession({
      source: source601h,
      hostExecutor: host601,
    });
    const hostCtx601 = new FakeModelContext();
    const hostAdapter601 = createWebMcpAdapter({
      gateway,
      modelContext: hostCtx601,
      buildSession: hostSession601,
    });
    hostAdapter601.register();
    const hostPlan601 = await hostCtx601.executeTool("build.plan", {});
    const hostExec601 = await hostCtx601.executeTool("build.execute", {
      destination: "dist/games/webmcp601h",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: revisionOf(hostPlan601),
    });
    eq(
      hostExec601.ok,
      false,
      "601 host execute + mutation during build: refused, stale result not presented",
    );
    eq(
      errorOf(hostExec601).cause,
      "revision_conflict",
      "601 host execute drift: typed revision_conflict",
    );
    hostAdapter601.dispose();
    adapter601.dispose();
  }

  // ── TASK-606 (L17-09 R22): one capture for plan + packaging ──
  // 25-file source (the R17 ui-lumi.mjs shape): prepare does
  // capture (25) + final verify re-read (25) = 50 content reads,
  // vs 150 on the pre-606 TASK-601 flow (plan x2 + collect +
  // verify + settled x2) and 75 on the R17 plan+pack slice.
  // Times are published raw (median/p95, cold/warm split); the
  // byte saving is never attributed to the times.
  {
    const enc606 = new TextEncoder();
    const scene606 = (id: string, name: string, marker: string): string =>
      JSON.stringify({
        version: "0.1",
        scene_id: id,
        name,
        entities: [{ id: marker, components: [] }],
      });
    const makeFiles606 = (
      projectName: string,
      betaMarker: string,
    ): Map<string, Uint8Array> => {
      const map = new Map<string, Uint8Array>([
        [
          "project.json",
          enc606.encode(
            JSON.stringify({
              version: "1.0",
              name: projectName,
              scenes: ["Alpha", "Beta"],
              active_scene: "Alpha",
            }),
          ),
        ],
        [
          "scenes/Alpha.scene.json",
          enc606.encode(scene606("id-alpha606", "Alpha", "a1-606")),
        ],
        [
          "scenes/Beta.scene.json",
          enc606.encode(scene606("id-beta606", "Beta", betaMarker)),
        ],
      ]);
      for (let i = 0; i < 22; i += 1) {
        map.set(
          `data/file${String(i).padStart(2, "0")}.txt`,
          enc606.encode(`filler-606-${i}-${"x".repeat(64)}`),
        );
      }
      return map;
    };
    const files606 = makeFiles606("webmcp606", "b1-606");
    let reads606 = 0;
    const source606: BuildExportSource = {
      listTree: async () => [...files606.keys()],
      loadBinary: async (p) => {
        reads606 += 1;
        const hit = files606.get(p);
        if (!hit) throw new Error(`fake source606: no such file ${p}`);
        return hit;
      },
    };
    const downloads606: BuildExportPackage[] = [];
    const session606 = createWebMcpBuildSession({
      source: source606,
      downloadPackage: (pkg) => {
        downloads606.push(pkg);
      },
    });
    reads606 = 0;
    const plan606 = await session606.plan({});
    eq(plan606.ok, true, "606 plan: ok");
    eq(reads606, 50, "606 plan: TASK-601 two-collect guard unchanged (2 x 25)");
    const rev606 = (plan606.identity as Record<string, unknown>)
      .revision as string;
    const prepArgs606 = {
      destination: "dist/games/webmcp606",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: rev606,
    };
    reads606 = 0;
    const prep606 = await session606.prepare({ ...prepArgs606 });
    eq(prep606.ok, true, "606 prepare pinned: ok");
    eq(
      reads606,
      50,
      "606 AC1 prepare: 50 content reads (capture 25 + final verify 25)",
    );
    eq(downloads606.length, 1, "606 prepare: one download");
    // ZIP esperado: direct builder over the same stable source.
    reads606 = 0;
    const direct606 = await buildBuildExportPackage(source606, {
      mode: "build",
      profile: "desktop",
      target: "linux",
      destination: "dist/games/webmcp606",
      startScenePath: null,
      openedFingerprint: rev606,
    });
    eq(reads606, 50, "606 direct builder: collect + verify re-read (2 x 25)");
    eq(
      downloads606[0].packageSha256,
      direct606.packageSha256,
      "606 ZIP: package sha256 matches direct package of same revision",
    );
    eq(
      Array.from(downloads606[0].zipBytes),
      Array.from(direct606.zipBytes),
      "606 ZIP: bytes identical to direct package",
    );
    eq(
      downloads606[0].manifest.fingerprintBefore,
      rev606,
      "606 manifest: fingerprintBefore is the packed revision",
    );
    eq(
      downloads606[0].manifest.fingerprintAfter,
      rev606,
      "606 manifest: fingerprintAfter confirms no drift",
    );
    eq(
      downloads606[0].changedDuringBuild,
      false,
      "606 prepare: changedDuringBuild false on stable source",
    );
    // No snapshot cache across requests: a repeat prepare re-reads.
    reads606 = 0;
    const prep606b = await session606.prepare({ ...prepArgs606 });
    eq(prep606b.ok, true, "606 repeat prepare: ok");
    eq(
      reads606,
      50,
      "606 AC2 repeat: 50 reads again (capture not cached across requests)",
    );
    eq(downloads606.length, 2, "606 repeat prepare: second download");
    eq(
      downloads606[1].packageSha256,
      downloads606[0].packageSha256,
      "606 repeat: identical package sha256",
    );

    // AC2: a mid-build edit still blocks the pinned delivery via
    // the conserved final drift check (builder verify re-read).
    const files606d = makeFiles606("webmcp606d", "b1-606d");
    let armed606 = false;
    let projectLoads606 = 0;
    const source606d: BuildExportSource = {
      listTree: async () => [...files606d.keys()],
      loadBinary: async (p) => {
        if (armed606 && p === "project.json") {
          projectLoads606 += 1;
          if (projectLoads606 === 2) {
            files606d.set(
              "scenes/Beta.scene.json",
              enc606.encode(scene606("id-beta606", "Beta", "b2-midbuild606")),
            );
          }
        }
        const hit = files606d.get(p);
        if (!hit) throw new Error(`fake source606d: no such file ${p}`);
        return hit;
      },
    };
    const downloads606d: BuildExportPackage[] = [];
    const session606d = createWebMcpBuildSession({
      source: source606d,
      downloadPackage: (pkg) => {
        downloads606d.push(pkg);
      },
    });
    const plan606d = await session606d.plan({});
    armed606 = true;
    projectLoads606 = 0;
    let driftCause606 = "";
    try {
      await session606d.prepare({
        destination: "dist/games/webmcp606d",
        confirm_destination: true,
        confirm_execution: true,
        expected_revision: (plan606d.identity as Record<string, unknown>)
          .revision,
      });
    } catch (error) {
      driftCause606 = String((error as { cause?: unknown }).cause ?? "");
    }
    armed606 = false;
    eq(
      driftCause606,
      "revision_conflict",
      "606 AC2 mid-build edit: typed revision_conflict",
    );
    eq(downloads606d.length, 0, "606 AC2 mid-build edit: zero downloads");

    // AC2: no cache between projects — a second project prepares
    // from its own source and leaves the first source untouched.
    const readsBefore606 = reads606;
    const files606p2 = makeFiles606("webmcp606-second", "b1-606p2");
    let reads606p2 = 0;
    const source606p2: BuildExportSource = {
      listTree: async () => [...files606p2.keys()],
      loadBinary: async (p) => {
        reads606p2 += 1;
        const hit = files606p2.get(p);
        if (!hit) throw new Error(`fake source606p2: no such file ${p}`);
        return hit;
      },
    };
    const session606p2 = createWebMcpBuildSession({
      source: source606p2,
      downloadPackage: () => {},
    });
    const plan606p2 = await session606p2.plan({});
    reads606p2 = 0;
    const prep606p2 = await session606p2.prepare({
      destination: "dist/games/webmcp606p2",
      confirm_destination: true,
      confirm_execution: true,
      expected_revision: (plan606p2.identity as Record<string, unknown>)
        .revision,
    });
    eq(
      (prep606p2.identity as Record<string, unknown>).project_name,
      "webmcp606-second",
      "606 AC2 second project: identity is its own",
    );
    eq(reads606p2, 50, "606 AC2 second project: 50 reads on its own source");
    eq(
      reads606,
      readsBefore606,
      "606 AC2 second project: first source untouched (no cross-project cache)",
    );

    // AC3: 10 cold + 10 warm prepares over the 25-file source.
    // Cold = first prepare of a fresh session; warm = repeated
    // prepares on one warmed session. Raw medians/p95 only; no
    // byte-saving percentage is attributed to these times.
    const summarize606 = (
      xs: readonly number[],
    ): { median: number; p95: number } => {
      const sorted = [...xs].sort((a, b) => a - b);
      const mid = Math.floor(sorted.length / 2);
      const median =
        sorted.length % 2 === 0
          ? (sorted[mid - 1] + sorted[mid]) / 2
          : sorted[mid];
      const p95 = sorted[Math.max(0, Math.ceil(0.95 * sorted.length) - 1)];
      return { median, p95 };
    };
    const coldMs606: number[] = [];
    for (let i = 0; i < 10; i += 1) {
      const coldSession = createWebMcpBuildSession({
        source: source606,
        downloadPackage: () => {},
      });
      const coldPlan = await coldSession.plan({});
      const t0 = performance.now();
      await coldSession.prepare({
        destination: "dist/games/webmcp606",
        confirm_destination: true,
        confirm_execution: true,
        expected_revision: (coldPlan.identity as Record<string, unknown>)
          .revision,
      });
      coldMs606.push(performance.now() - t0);
    }
    const warmSession = createWebMcpBuildSession({
      source: source606,
      downloadPackage: () => {},
    });
    await warmSession.prepare({ ...prepArgs606 });
    const warmMs606: number[] = [];
    let maxWarmReads606 = 0;
    for (let i = 0; i < 10; i += 1) {
      reads606 = 0;
      const t0 = performance.now();
      await warmSession.prepare({ ...prepArgs606 });
      warmMs606.push(performance.now() - t0);
      maxWarmReads606 = Math.max(maxWarmReads606, reads606);
    }
    const cold606 = summarize606(coldMs606);
    const warm606 = summarize606(warmMs606);
    console.log(
      `606 timing cold n=10 (first prepare per fresh session): median=${cold606.median.toFixed(2)}ms p95=${cold606.p95.toFixed(2)}ms`,
    );
    console.log(
      `606 timing warm n=10 (same warmed session): median=${warm606.median.toFixed(2)}ms p95=${warm606.p95.toFixed(2)}ms`,
    );
    check(
      Number.isFinite(cold606.median) && cold606.median > 0,
      "606 AC3 cold: median published from 10 reps",
    );
    check(
      Number.isFinite(warm606.median) && warm606.median > 0,
      "606 AC3 warm: median published from 10 reps",
    );
    eq(
      maxWarmReads606,
      50,
      "606 AC3 warm reps: every prepare stays at 50 reads",
    );
  }

  // ── TASK-794: rig lane (rig.get / rig.set_instance_bone_rotation /
  // rig.edit_clip_rotation_key) over the open graphic session ──────────
  {
    const rigCatalog = WEBMCP_CATALOG.filter((entry) =>
      entry.toolName.startsWith("rig."),
    ).map((entry) => entry.toolName);
    eq(
      rigCatalog,
      [
        "rig.get",
        "rig.edit_clip_rotation_key",
        "rig.set_instance_bone_rotation",
      ],
      "794 catalog: exactly the three rig WebMCP tools (inventory order)",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "rig.get")
        ?.requiredPermission,
      "project.read",
      "794 catalog: rig.get is project.read",
    );
    eq(
      WEBMCP_CATALOG.find(
        (entry) => entry.toolName === "rig.set_instance_bone_rotation",
      )?.requiredPermission,
      "project.external-write",
      "794 catalog: rig.set_instance_bone_rotation requires external-write",
    );

    const rigSession = makeFakeBridge();
    rigSession.installRigFixture();
    const rigGateway = createEditorGateway(rigSession.bridge);
    const rigClient = new FakeModelContext();
    const rigAdapter = createWebMcpAdapter({
      gateway: rigGateway,
      modelContext: rigClient,
    });
    eq(rigAdapter.register(), true, "794 adapter: registration ok");
    check(
      rigClient.tools.has("rig.get") &&
        rigClient.tools.has("rig.set_instance_bone_rotation") &&
        rigClient.tools.has("rig.edit_clip_rotation_key"),
      "794 adapter: three rig tools registered",
    );

    // Read: bounded RigInfo summary + session/rig identity.
    const got = await rigClient.executeTool("rig.get", {});
    eq(got.ok, true, "794 rig.get: ok");
    eq(got.scene_id, "scene-1", "794 rig.get: scene/session id");
    eq(
      got.rig_revision,
      rigSession.rigRevision(),
      "794 rig.get: rig revision matches the bridge",
    );
    const gotRig = got.rig as Record<string, unknown>;
    eq(gotRig.rig_revision, got.rig_revision, "794 rig.get: rig.rig_revision");
    eq(gotRig.bone_count, 3, "794 rig.get: bone_count");
    eq(gotRig.skin_ids, ["default"], "794 rig.get: skin_ids");
    eq(gotRig.active_skin, "default", "794 rig.get: active_skin");
    eq(gotRig.clip_names, ["walk"], "794 rig.get: clip_names");
    eq(gotRig.active_clip, "walk", "794 rig.get: active_clip");
    eq(
      gotRig.definition_ids,
      ["biped_definition"],
      "794 rig.get: definition_ids",
    );
    eq(
      gotRig.instance_ids,
      ["biped_default_instance", "hero_b"],
      "794 rig.get: two instance ids",
    );
    eq(gotRig.selected_instance, "hero_b", "794 rig.get: selected instance");
    check(!("path" in gotRig), "794 rig.get: bounded summary has no path");

    // AC1: edit a chest key with the rig revision, then rotate the
    // instance bone — the sibling instance stays untouched.
    const rev0 = got.rig_revision as string;
    const edited = await rigClient.executeTool("rig.edit_clip_rotation_key", {
      clip_name: "walk",
      bone: "chest",
      key_index: 0,
      rotation_rad: 0.5,
      expected_revision: rev0,
      expected_scene_id: got.scene_id,
      include_snapshot: true,
    });
    eq(edited.ok, true, "794 AC1 edit key: ok");
    check(
      edited.rig_revision !== rev0,
      "794 AC1 edit key: rig revision advances",
    );
    const editedDelta = edited.delta as Record<string, unknown>;
    eq(editedDelta.before_revision, rev0, "794 AC1 edit key: delta before");
    eq(
      editedDelta.after_revision,
      edited.rig_revision,
      "794 AC1 edit key: delta after equals revision",
    );
    check(
      (editedDelta.changed as string[]).includes("clips"),
      "794 AC1 edit key: delta reports the clips section",
    );
    const editedState = edited.rig_state as FakeRigState;
    const heroAfterKey = editedState.instances.find(
      (instance) => instance.id === "hero_b",
    );
    eq(
      heroAfterKey?.clips[0]?.tracks.find((track) => track.bone === "chest")
        ?.rotation[0]?.rotation_rad,
      0.5,
      "794 AC1 edit key: chest key updated on hero_b",
    );
    eq(
      editedState.instances.find(
        (instance) => instance.id === "biped_default_instance",
      )?.pose.overrides,
      {},
      "794 AC1 edit key: sibling instance pose intact",
    );
    eq(
      rigSession.rigRevision(),
      edited.rig_revision,
      "794 AC1 edit key: persisted revision matches",
    );

    const rev1 = edited.rig_revision as string;
    const rotated = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 0.75,
        expected_revision: rev1,
        expected_scene_id: got.scene_id,
        include_snapshot: true,
      },
    );
    eq(rotated.ok, true, "794 AC1 rotate instance bone: ok");
    const rotatedDelta = rotated.delta as Record<string, unknown>;
    eq(rotatedDelta.before_revision, rev1, "794 AC1 rotate: delta before");
    eq(
      rotatedDelta.after_revision,
      rotated.rig_revision,
      "794 AC1 rotate: delta after equals revision",
    );
    check(
      (rotatedDelta.changed as string[]).includes("instances"),
      "794 AC1 rotate: delta reports the instances section",
    );
    const rotatedState = rotated.rig_state as FakeRigState;
    eq(
      rotatedState.instances.find((instance) => instance.id === "hero_b")?.pose
        .overrides.chest?.rotation_rad,
      0.75,
      "794 AC1 rotate: hero_b chest rotation confirmed in the result state",
    );
    eq(
      rotatedState.instances.find(
        (instance) => instance.id === "biped_default_instance",
      )?.pose.overrides,
      {},
      "794 AC1 rotate: sibling instance remains untouched",
    );
    const readBack = await rigClient.executeTool("rig.get", {});
    eq(
      readBack.rig_revision,
      rotated.rig_revision,
      "794 AC1 read-back: rig.get returns the new revision",
    );
    eq(
      (readBack.rig as Record<string, unknown>).selected_instance,
      "hero_b",
      "794 AC1 read-back: selected instance preserved",
    );
    eq(
      rigSession.rigRevision(),
      rotated.rig_revision,
      "794 AC1 read-back persisted",
    );

    // TASK-508 contract: a same-state mutation is a typed no-op, never
    // an accredited success; a stale revision is a typed conflict and
    // leaves the document untouched.
    const noop = await rigClient.executeTool("rig.set_instance_bone_rotation", {
      instance_id: "hero_b",
      bone: "chest",
      rotation_rad: 0.75,
      expected_revision: rotated.rig_revision,
    });
    eq(noop.ok, false, "794 no-op: never ok");
    eq(
      (noop.error as Record<string, unknown>).cause,
      "effect_no_op",
      "794 no-op: typed effect_no_op cause",
    );
    eq(
      rigSession.rigRevision(),
      rotated.rig_revision,
      "794 no-op: revision unchanged",
    );

    const stale = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 1.1,
        expected_revision: rev1,
        expected_scene_id: got.scene_id,
      },
    );
    eq(stale.ok, false, "794 AC3 stale revision: refused");
    const staleErr = stale.error as Record<string, unknown>;
    eq(
      staleErr.cause,
      "revision_conflict",
      "794 AC3 stale revision: typed revision_conflict cause",
    );
    eq(staleErr.expected_revision, rev1, "794 AC3 stale: expected revision");
    eq(
      staleErr.actual_revision,
      rotated.rig_revision,
      "794 AC3 stale: actual revision",
    );
    eq(
      rigSession.rigRevision(),
      rotated.rig_revision,
      "794 AC3 stale revision: document untouched",
    );
    eq(
      rigSession
        .rigState()
        ?.instances.find((instance) => instance.id === "hero_b")?.pose.overrides
        .chest?.rotation_rad,
      0.75,
      "794 AC3 stale revision: pose untouched",
    );

    const unknown = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "no-such-inst",
        bone: "chest",
        rotation_rad: 0.1,
        expected_revision: rotated.rig_revision,
      },
    );
    eq(unknown.ok, false, "794 unknown instance: refused");
    const unknownErr = unknown.error as Record<string, unknown>;
    eq(
      unknownErr.cause,
      "unknown_instance",
      "794 unknown instance: typed cause",
    );
    eq(
      unknownErr.instance,
      "no-such-inst",
      "794 unknown instance: instance field",
    );
    eq(
      rigSession.rigRevision(),
      rotated.rig_revision,
      "794 unknown instance: document untouched",
    );

    // AC3 session change: the same rig revision exists in the new
    // scene, so only the session token from rig.get catches it. The
    // mutation must not touch the new session's document.
    const beforeSwitch = rigSession.rigRevision();
    rigSession.switchScene("scene-2", "Other Scene");
    const moved = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 2.0,
        expected_revision: rotated.rig_revision,
        expected_scene_id: got.scene_id,
      },
    );
    eq(moved.ok, false, "794 AC3 session change: refused");
    const movedErr = moved.error as Record<string, unknown>;
    eq(
      movedErr.cause,
      "session_changed",
      "794 AC3 session change: typed session_changed cause",
    );
    eq(
      movedErr.expected_scene_id,
      "scene-1",
      "794 AC3 session change: expected scene",
    );
    eq(
      movedErr.actual_scene_id,
      "scene-2",
      "794 AC3 session change: actual scene",
    );
    eq(
      rigSession.rigRevision(),
      beforeSwitch,
      "794 AC3 session change: new session document untouched",
    );
    eq(
      rigSession
        .rigState()
        ?.instances.find((instance) => instance.id === "hero_b")?.pose.overrides
        .chest?.rotation_rad,
      0.75,
      "794 AC3 session change: pose untouched",
    );
    // A fresh read in the new session yields its token and a fresh
    // guarded mutation applies there.
    const got2 = await rigClient.executeTool("rig.get", {});
    eq(got2.scene_id, "scene-2", "794 new session: rig.get reports scene-2");
    const applied2 = await rigClient.executeTool("rig.edit_clip_rotation_key", {
      clip_name: "walk",
      bone: "chest",
      key_index: 1,
      rotation_rad: 0.33,
      expected_revision: got2.rig_revision,
      expected_scene_id: got2.scene_id,
    });
    eq(
      applied2.ok,
      true,
      "794 new session: guarded mutation applies with fresh token",
    );
    eq(
      rigSession
        .rigState()
        ?.instances.find((instance) => instance.id === "hero_b")?.clips[0]
        ?.tracks[0]?.rotation[1]?.rotation_rad,
      0.33,
      "794 new session: key 1 updated",
    );

    // Argument validation: wrong shapes are invalid_input, never a
    // mutation; a path argument is rejected (open session is scope).
    const badNumber = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      { instance_id: "hero_b", bone: "chest", rotation_rad: "0.5" },
    );
    eq(badNumber.ok, false, "794 invalid arg: refused");
    eq(
      (badNumber.error as Record<string, unknown>).code,
      "invalid_input",
      "794 invalid arg: invalid_input code",
    );
    const badIndex = await rigClient.executeTool("rig.edit_clip_rotation_key", {
      clip_name: "walk",
      bone: "chest",
      key_index: -1,
      rotation_rad: 0.2,
    });
    eq(badIndex.ok, false, "794 invalid key_index: refused");
    eq(
      (badIndex.error as Record<string, unknown>).code,
      "invalid_input",
      "794 invalid key_index: invalid_input code",
    );
    const badBoolean = await rigClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 0.2,
        include_snapshot: "yes",
      },
    );
    eq(badBoolean.ok, false, "794 invalid include_snapshot: refused");
    eq(
      (badBoolean.error as Record<string, unknown>).code,
      "invalid_input",
      "794 invalid include_snapshot: invalid_input code",
    );
    const pathArg = await rigClient.executeTool("rig.get", {
      path: "scenes/a.scene.json",
    });
    eq(pathArg.ok, false, "794 rig.get path: rejected");
    eq(
      (pathArg.error as Record<string, unknown>).code,
      "invalid_input",
      "794 rig.get path: invalid_input code",
    );

    // Malformed bridge replies are never accredited ok:true; missing
    // exports surface typed export_not_available; a snapshot that
    // does not show the requested effect surfaces effect_unconfirmed.
    const malformedRigClient = new FakeModelContext();
    const malformedRigBridge: WindowWithBridge = {
      ...rigSession.bridge,
      get_rig_studio: () =>
        JSON.stringify({ ok: true, state: { instances: [] }, revision: null }),
    };
    const malformedRigAdapter = createWebMcpAdapter({
      gateway: createEditorGateway(malformedRigBridge),
      modelContext: malformedRigClient,
    });
    malformedRigAdapter.register();
    const malformedRead = await malformedRigClient.executeTool("rig.get", {});
    eq(malformedRead.ok, false, "794 malformed rig.get: never ok");
    eq(
      (malformedRead.error as Record<string, unknown>).cause,
      "malformed_rig_result",
      "794 malformed rig.get: typed malformed_rig_result",
    );
    malformedRigAdapter.dispose();

    const badDeltaClient = new FakeModelContext();
    const badDeltaBridge: WindowWithBridge = {
      ...rigSession.bridge,
      rig_studio_set_instance_bone_rotation: () =>
        JSON.stringify({
          ok: true,
          revision: "rig-after",
          delta: {
            before_revision: rigSession.rigRevision(),
            after_revision: "rig-other",
            changed: ["instances"],
          },
          response_mode: "delta",
        }),
    };
    const badDeltaAdapter = createWebMcpAdapter({
      gateway: createEditorGateway(badDeltaBridge),
      modelContext: badDeltaClient,
    });
    badDeltaAdapter.register();
    const badDelta = await badDeltaClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 0.9,
        expected_revision: rigSession.rigRevision(),
      },
    );
    eq(badDelta.ok, false, "794 incoherent delta: never ok");
    eq(
      (badDelta.error as Record<string, unknown>).cause,
      "malformed_rig_result",
      "794 incoherent delta: typed malformed_rig_result",
    );
    badDeltaAdapter.dispose();

    const unconfirmedClient = new FakeModelContext();
    const unconfirmedBridge: WindowWithBridge = {
      ...rigSession.bridge,
      rig_studio_set_instance_bone_rotation: () =>
        JSON.stringify({
          ok: true,
          revision: "rig-next",
          delta: {
            before_revision: rigSession.rigRevision(),
            after_revision: "rig-next",
            changed: ["instances"],
          },
          response_mode: "snapshot",
          state: rigSession.rigState(),
        }),
    };
    const unconfirmedAdapter = createWebMcpAdapter({
      gateway: createEditorGateway(unconfirmedBridge),
      modelContext: unconfirmedClient,
    });
    unconfirmedAdapter.register();
    const unconfirmed = await unconfirmedClient.executeTool(
      "rig.set_instance_bone_rotation",
      {
        instance_id: "hero_b",
        bone: "chest",
        rotation_rad: 9.0,
        expected_revision: rigSession.rigRevision(),
        include_snapshot: true,
      },
    );
    eq(
      unconfirmed.ok,
      false,
      "794 snapshot without requested effect: never ok",
    );
    eq(
      (unconfirmed.error as Record<string, unknown>).cause,
      "effect_unconfirmed",
      "794 snapshot without effect: typed effect_unconfirmed",
    );
    unconfirmedAdapter.dispose();

    const noBridgeClient = new FakeModelContext();
    const noRigBridge: WindowWithBridge = {
      get_scene_snapshot: () => JSON.stringify(rigSession.doc),
      get_scene_revision: () => "1:scene-2",
    };
    const noBridgeAdapter = createWebMcpAdapter({
      gateway: createEditorGateway(noRigBridge),
      modelContext: noBridgeClient,
    });
    noBridgeAdapter.register();
    const missingExport = await noBridgeClient.executeTool("rig.get", {});
    eq(missingExport.ok, false, "794 missing rig bridge: never ok");
    eq(
      (missingExport.error as Record<string, unknown>).cause,
      "export_not_available",
      "794 missing rig bridge: typed export_not_available",
    );
    const missingMutation = await noBridgeClient.executeTool(
      "rig.set_instance_bone_rotation",
      { instance_id: "hero_b", bone: "chest", rotation_rad: 0.1 },
    );
    eq(missingMutation.ok, false, "794 missing rig mutation: never ok");
    eq(
      (missingMutation.error as Record<string, unknown>).cause,
      "export_not_available",
      "794 missing rig mutation: typed export_not_available",
    );
    noBridgeAdapter.dispose();

    // Scene without a rig: rig.get succeeds with null revision and
    // empty lists; a guarded mutation fails typed no_rig_state.
    const emptyRigSession = makeFakeBridge();
    emptyRigSession.clearRig();
    const emptyRigClient = new FakeModelContext();
    const emptyRigAdapter = createWebMcpAdapter({
      gateway: createEditorGateway(emptyRigSession.bridge),
      modelContext: emptyRigClient,
    });
    emptyRigAdapter.register();
    const noRig = await emptyRigClient.executeTool("rig.get", {});
    eq(noRig.ok, true, "794 no-rig rig.get: read succeeds");
    eq(noRig.rig_revision, null, "794 no-rig rig.get: null rig revision");
    eq(
      (noRig.rig as Record<string, unknown>).bone_count,
      0,
      "794 no-rig rig.get: empty summary",
    );
    const noRigMut = await emptyRigClient.executeTool(
      "rig.set_instance_bone_rotation",
      { instance_id: "hero_b", bone: "chest", rotation_rad: 0.5 },
    );
    eq(noRigMut.ok, false, "794 no-rig mutation: refused");
    eq(
      (noRigMut.error as Record<string, unknown>).cause,
      "no_rig_state",
      "794 no-rig mutation: typed no_rig_state",
    );
    emptyRigAdapter.dispose();

    rigAdapter.dispose();
  }

  // ── TASK-796: level lane (asset.open / asset.create_tile_layer /
  // asset.paint_tile / asset.erase_tile) over the open graphic
  // session. The fake bridge below mirrors the Rust level lane
  // semantics (`wasm_tile` `level_studio_*_inner`): catalog target
  // resolution, focused-asset session identity, revision CAS,
  // paint-time generation bump, snapshot state shape, and the
  // shared typed error projection. Real-browser evidence lives in
  // tests/webmcp-real-session.spec.ts; this node proof pins the
  // adapter accreditation logic against Rust-shaped envelopes.
  {
    const assetCatalog = WEBMCP_CATALOG.filter((entry) =>
      entry.toolName.startsWith("asset."),
    ).map((entry) => entry.toolName);
    eq(
      assetCatalog,
      [
        "asset.open",
        "asset.create_tile_layer",
        "asset.paint_tile",
        "asset.erase_tile",
      ],
      "796 catalog: exactly the four level WebMCP tools (inventory order)",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "asset.open")
        ?.requiredPermission,
      "project.read",
      "796 catalog: asset.open is project.read",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "asset.paint_tile")
        ?.requiredPermission,
      "project.external-write",
      "796 catalog: asset.paint_tile requires external-write",
    );

    interface FakeLevelCell {
      tileset_id: string;
      local_index: number;
    }
    interface FakeLevelLayer {
      id: string;
      name: string;
      tileset_id: string;
      order: number;
      generation: number;
      grid_width: number;
      grid_height: number;
      grid: Map<string, FakeLevelCell>;
    }
    interface FakeLevelDoc {
      asset_id: string;
      logical_path: string;
      mutations: number;
      layers: FakeLevelLayer[];
    }
    const levelDocs = new Map<string, FakeLevelDoc>();
    const seedLevelDoc = (path: string, assetId: string): void => {
      levelDocs.set(path, {
        asset_id: assetId,
        logical_path: path,
        mutations: 0,
        layers: [
          {
            id: "tiles",
            name: "Ground",
            tileset_id: "ts1",
            order: 0,
            generation: 0,
            grid_width: 50,
            grid_height: 50,
            grid: new Map<string, FakeLevelCell>(),
          },
        ],
      });
    };
    seedLevelDoc("levels/a", "level-a");
    seedLevelDoc("levels/b", "level-b");
    let focusedLevelPath: string | null = null;
    const levelRevisionOf = (doc: FakeLevelDoc): string =>
      `${doc.asset_id}@${doc.mutations}`;
    const normalizeLevelPath = (path: string): string =>
      path
        .trim()
        .toLowerCase()
        .replace(/\\/g, "/")
        .replace(/\/{2,}/g, "/")
        .replace(/^\/+|\/+$/g, "");
    const levelLayerSummary = (
      layer: FakeLevelLayer,
    ): Record<string, unknown> => ({
      id: layer.id,
      name: layer.name,
      order: layer.order,
      tileset_id: layer.tileset_id,
      grid_width: layer.grid_width,
      grid_height: layer.grid_height,
      generation: layer.generation,
      tile_count: layer.grid.size,
    });
    const levelAssetSummary = (doc: FakeLevelDoc): Record<string, unknown> => ({
      asset_id: doc.asset_id,
      logical_path: doc.logical_path,
      role: "level",
      version: 1,
      entity_count: 0,
      layer_ids: doc.layers.map((layer) => layer.id),
      tile_layers: doc.layers.map(levelLayerSummary),
    });
    const levelDocState = (doc: FakeLevelDoc): Record<string, unknown> => ({
      asset_id: doc.asset_id,
      logical_path: doc.logical_path,
      role: "level",
      version: 1,
      entities: [],
      layers: doc.layers.map((layer) => ({
        kind: "tile",
        id: layer.id,
        name: layer.name,
        tileset_id: layer.tileset_id,
        grid: Object.fromEntries(
          [...layer.grid.entries()].map(([key, cell]) => [key, { ...cell }]),
        ),
        order: layer.order,
        generation: layer.generation,
        grid_width: layer.grid_width,
        grid_height: layer.grid_height,
      })),
    });
    const levelError = (error: Record<string, unknown>): string =>
      JSON.stringify({ ok: false, error });
    type LevelGuard =
      { doc: FakeLevelDoc; before: string } | { refused: string };
    const levelGuard = (
      assetRef: string,
      expectedRevision: string | null | undefined,
    ): LevelGuard => {
      const requested = normalizeLevelPath(assetRef);
      const focused =
        focusedLevelPath === null ? undefined : levelDocs.get(focusedLevelPath);
      if (
        !focused ||
        (focused.logical_path !== requested && focused.asset_id !== assetRef)
      ) {
        return {
          refused: levelError({
            code: "session_changed",
            message:
              "graphic session changed: focused asset differs; nothing was mutated",
            expected_logical_path: requested,
            actual_logical_path: focused?.logical_path ?? null,
            actual_asset_id: focused?.asset_id ?? null,
          }),
        };
      }
      const before = levelRevisionOf(focused);
      if (expectedRevision != null && expectedRevision !== before) {
        return {
          refused: levelError({
            code: "revision_conflict",
            message: "level studio revision conflict; refusing to overwrite",
            expected_revision: expectedRevision,
            actual_revision: before,
          }),
        };
      }
      return { doc: focused, before };
    };
    const levelSuccess = (
      doc: FakeLevelDoc,
      before: string,
      changedSection: string,
      includeSnapshot: boolean,
      extra: Record<string, unknown>,
    ): string => {
      const after = levelRevisionOf(doc);
      return JSON.stringify({
        ok: true,
        revision: after,
        asset_id: doc.asset_id,
        logical_path: doc.logical_path,
        delta: {
          before_revision: before,
          after_revision: after,
          changed: [changedSection],
        },
        response_mode: includeSnapshot ? "snapshot" : "delta",
        ...extra,
        ...(includeSnapshot ? { state: levelDocState(doc) } : {}),
      });
    };
    const levelBridge: WindowWithBridge = {
      open_scene_asset: (assetId: string) => {
        const doc = [...levelDocs.values()].find(
          (candidate) => candidate.asset_id === assetId,
        );
        if (!doc) throw new Error(`Asset not found: ${assetId}`);
        focusedLevelPath = doc.logical_path;
        return JSON.stringify(levelDocState(doc));
      },
      get_level_studio: () => {
        const doc =
          focusedLevelPath === null
            ? undefined
            : levelDocs.get(focusedLevelPath);
        if (!doc) {
          return JSON.stringify({ ok: true, asset: null, revision: null });
        }
        return JSON.stringify({
          ok: true,
          asset: levelAssetSummary(doc),
          revision: levelRevisionOf(doc),
        });
      },
      level_studio_open_target: (logicalPath: string) => {
        const normalized = normalizeLevelPath(logicalPath);
        const doc = levelDocs.get(normalized);
        if (!doc) {
          return levelError({
            code: "not_found",
            message: `scene not found: assets/${normalized}.asset.json`,
          });
        }
        return JSON.stringify({
          ok: true,
          asset_id: doc.asset_id,
          logical_path: doc.logical_path,
          role: "level",
          current_version: 1,
        });
      },
      level_studio_create_tile_layer: (
        assetRef: string,
        layerId: string,
        name: string,
        tilesetId: string,
        gridWidth?: number | null,
        gridHeight?: number | null,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = levelGuard(assetRef, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const { doc, before } = guard;
        if (doc.layers.some((layer) => layer.id === layerId)) {
          return levelError({
            code: "already_exists",
            message: `scene already exists: ${layerId}`,
          });
        }
        const layer: FakeLevelLayer = {
          id: layerId,
          name,
          tileset_id: tilesetId,
          order: doc.layers.reduce(
            (max, candidate) => Math.max(max, candidate.order + 1),
            0,
          ),
          generation: 0,
          grid_width: gridWidth ?? 50,
          grid_height: gridHeight ?? 50,
          grid: new Map<string, FakeLevelCell>(),
        };
        doc.layers.push(layer);
        doc.mutations += 1;
        return levelSuccess(doc, before, "layers", includeSnapshot ?? false, {
          layer_id: layerId,
          layer: levelLayerSummary(layer),
        });
      },
      level_studio_paint_tile: (
        assetRef: string,
        layerId: string,
        x: number,
        y: number,
        tilesetId: string,
        localIndex: number,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = levelGuard(assetRef, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const { doc, before } = guard;
        const layer = doc.layers.find((candidate) => candidate.id === layerId);
        if (!layer) {
          return levelError({
            code: "not_found",
            message: `scene not found: ${layerId}`,
          });
        }
        layer.grid.set(`${x},${y}`, {
          tileset_id: tilesetId,
          local_index: localIndex,
        });
        layer.generation += 1;
        doc.mutations += 1;
        return levelSuccess(doc, before, "tiles", includeSnapshot ?? false, {
          layer_id: layerId,
          layer: levelLayerSummary(layer),
          cell: {
            layer_id: layerId,
            x,
            y,
            tileset_id: tilesetId,
            local_index: localIndex,
          },
        });
      },
      level_studio_erase_tile: (
        assetRef: string,
        layerId: string,
        x: number,
        y: number,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = levelGuard(assetRef, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const { doc, before } = guard;
        const layer = doc.layers.find((candidate) => candidate.id === layerId);
        if (!layer) {
          return levelError({
            code: "not_found",
            message: `scene not found: ${layerId}`,
          });
        }
        const key = `${x},${y}`;
        const erased = layer.grid.get(key);
        if (!erased) {
          return levelError({
            code: "not_found",
            message: `scene not found: ${layerId}`,
          });
        }
        layer.grid.delete(key);
        layer.generation += 1;
        doc.mutations += 1;
        return levelSuccess(doc, before, "tiles", includeSnapshot ?? false, {
          layer_id: layerId,
          layer: levelLayerSummary(layer),
          cell: {
            layer_id: layerId,
            x,
            y,
            tileset_id: erased.tileset_id,
            local_index: erased.local_index,
            erased: true,
          },
        });
      },
    };

    const levelGateway = createEditorGateway(levelBridge);
    const levelClient = new FakeModelContext();
    const levelAdapter = createWebMcpAdapter({
      gateway: levelGateway,
      modelContext: levelClient,
    });
    eq(levelAdapter.register(), true, "796 adapter: registration ok");
    check(
      levelClient.tools.has("asset.open") &&
        levelClient.tools.has("asset.create_tile_layer") &&
        levelClient.tools.has("asset.paint_tile") &&
        levelClient.tools.has("asset.erase_tile"),
      "796 adapter: four level tools registered",
    );

    // AC3 permission, identified by channel: describe exposes the
    // passport permission each level tool requires (advisory on
    // WebMCP; enforcement is the MCP server's --read-only gate).
    const describedPaint = await levelClient.executeTool("describe", {
      id: "asset.paint_tile",
    });
    eq(describedPaint.ok, true, "796 describe paint: ok");
    eq(
      describedPaint.effect,
      "external-write",
      "796 describe paint: external-write effect",
    );
    eq(
      describedPaint.required_permission,
      "project.external-write",
      "796 describe paint: project.external-write permission",
    );
    const describedOpen = await levelClient.executeTool("describe", {
      id: "asset.open",
    });
    eq(
      describedOpen.required_permission,
      "project.read",
      "796 describe open: project.read permission",
    );

    // Unknown logical path: typed not_found naming the store path.
    const missing = await levelClient.executeTool("asset.open", {
      logical_path: "levels/missing",
    });
    eq(missing.ok, false, "796 open missing: refused");
    eq(
      (missing.error as Record<string, unknown>).code,
      "not_found",
      "796 open missing: not_found code",
    );
    eq(
      (missing.error as Record<string, unknown>).cause,
      "not_found",
      "796 open missing: typed not_found cause",
    );

    // AC1 flow: open A first, then B; paint in B; reopen B and A.
    const openedA = await levelClient.executeTool("asset.open", {
      logical_path: "levels/a",
    });
    eq(openedA.ok, true, "796 open A: ok");
    eq(openedA.revision, "level-a@0", "796 open A: session revision");
    const openedB = await levelClient.executeTool("asset.open", {
      logical_path: "levels/b",
    });
    eq(openedB.ok, true, "796 open B: ok");
    eq(openedB.revision, "level-b@0", "796 open B: session revision");

    const painted = await levelClient.executeTool("asset.paint_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 2,
      y: 3,
      tileset_id: "ts1",
      local_index: 7,
      expected_revision: "level-b@0",
      include_snapshot: true,
    });
    eq(painted.ok, true, "796 paint B: ok");
    eq(
      (painted.cell as Record<string, unknown>).local_index,
      7,
      "796 paint B: cell echo carries the requested tile",
    );
    eq(
      (painted.delta as Record<string, unknown>).changed,
      ["tiles"],
      "796 paint B: delta names the tiles section",
    );
    const snapshotGrid = (
      (
        (painted.asset_state as Record<string, unknown>).layers as Record<
          string,
          unknown
        >[]
      )[0].grid as Record<string, Record<string, unknown>>
    )["2,3"];
    eq(
      snapshotGrid?.local_index,
      7,
      "796 paint B: snapshot shows the tile at (2,3)",
    );
    eq(painted.revision, "level-b@1", "796 paint B: revision moved");

    const reopenedB = await levelClient.executeTool("asset.open", {
      logical_path: "levels/b",
    });
    eq(reopenedB.ok, true, "796 reopen B: ok");
    eq(
      (
        (reopenedB.asset as Record<string, unknown>).tile_layers as Record<
          string,
          unknown
        >[]
      )[0].tile_count,
      1,
      "796 reopen B: painted tile persisted",
    );
    const reopenedA = await levelClient.executeTool("asset.open", {
      logical_path: "levels/a",
    });
    eq(
      (
        (reopenedA.asset as Record<string, unknown>).tile_layers as Record<
          string,
          unknown
        >[]
      )[0].tile_count,
      0,
      "796 reopen A: A gained no tile",
    );
    eq(reopenedA.revision, "level-a@0", "796 reopen A: A revision unchanged");

    // AC3 session change: B is focused again, painting A through
    // the lane refuses typed session_changed and mutates nothing.
    await levelClient.executeTool("asset.open", { logical_path: "levels/b" });
    const wrongSession = await levelClient.executeTool("asset.paint_tile", {
      logical_path: "levels/a",
      layer_id: "tiles",
      x: 0,
      y: 0,
      tileset_id: "ts1",
      local_index: 1,
    });
    eq(wrongSession.ok, false, "796 wrong-session paint: refused");
    eq(
      (wrongSession.error as Record<string, unknown>).cause,
      "session_changed",
      "796 wrong-session paint: typed session_changed",
    );
    const afterWrong = await levelClient.executeTool("asset.open", {
      logical_path: "levels/b",
    });
    eq(
      afterWrong.revision,
      "level-b@1",
      "796 wrong-session paint: B revision unchanged",
    );

    // AC3 stale revision: the revision from before the paint is
    // caducada; refusal mutates nothing.
    const stale = await levelClient.executeTool("asset.paint_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 5,
      y: 5,
      tileset_id: "ts1",
      local_index: 2,
      expected_revision: "level-b@0",
    });
    eq(stale.ok, false, "796 stale paint: refused");
    eq(
      (stale.error as Record<string, unknown>).cause,
      "revision_conflict",
      "796 stale paint: typed revision_conflict",
    );

    // create_tile_layer happy path + duplicate already_exists.
    const created = await levelClient.executeTool("asset.create_tile_layer", {
      logical_path: "levels/b",
      layer_id: "new_tiles",
      name: "New",
      tileset_id: "ts1",
    });
    eq(created.ok, true, "796 create layer: ok");
    eq(
      (created.layer as Record<string, unknown>).id,
      "new_tiles",
      "796 create layer: layer echo",
    );
    const duplicate = await levelClient.executeTool("asset.create_tile_layer", {
      logical_path: "levels/b",
      layer_id: "new_tiles",
      name: "New",
      tileset_id: "ts1",
    });
    eq(duplicate.ok, false, "796 duplicate layer: refused");
    eq(
      (duplicate.error as Record<string, unknown>).cause,
      "already_exists",
      "796 duplicate layer: typed already_exists",
    );

    // Erase the painted cell; erasing the empty cell refuses typed
    // not_found (the TileNotFound projection) and mutates nothing.
    const erased = await levelClient.executeTool("asset.erase_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 2,
      y: 3,
    });
    eq(erased.ok, true, "796 erase B cell: ok");
    eq(
      (erased.cell as Record<string, unknown>).erased,
      true,
      "796 erase B cell: erased echo",
    );
    const erasedAgain = await levelClient.executeTool("asset.erase_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 2,
      y: 3,
    });
    eq(erasedAgain.ok, false, "796 erase empty cell: refused");
    eq(
      (erasedAgain.error as Record<string, unknown>).cause,
      "not_found",
      "796 erase empty cell: typed not_found",
    );

    // Missing export and malformed bridge replies are never ok.
    const noLevelClient = new FakeModelContext();
    const noLevelAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({} as WindowWithBridge),
      modelContext: noLevelClient,
    });
    noLevelAdapter.register();
    const missingExport = await noLevelClient.executeTool("asset.paint_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 0,
      y: 0,
      tileset_id: "ts1",
      local_index: 1,
    });
    eq(missingExport.ok, false, "796 missing export paint: refused");
    eq(
      (missingExport.error as Record<string, unknown>).cause,
      "export_not_available",
      "796 missing export paint: typed export_not_available",
    );
    noLevelAdapter.dispose();

    const malformedClient = new FakeModelContext();
    const malformedAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({
        ...levelBridge,
        level_studio_paint_tile: () => "not json",
      }),
      modelContext: malformedClient,
    });
    malformedAdapter.register();
    const malformed = await malformedClient.executeTool("asset.paint_tile", {
      logical_path: "levels/b",
      layer_id: "tiles",
      x: 9,
      y: 9,
      tileset_id: "ts1",
      local_index: 1,
    });
    eq(malformed.ok, false, "796 malformed paint: never ok");
    eq(
      (malformed.error as Record<string, unknown>).cause,
      "malformed_level_result",
      "796 malformed paint: typed malformed_level_result",
    );
    malformedAdapter.dispose();

    levelAdapter.dispose();
  }

  // ── TASK-795: animation lane (anim.clip_list / anim.clip_upsert /
  // anim.marker_add / anim.assign) over the open graphic session.
  // The fake bridge below mirrors the Rust animation lane semantics
  // (`preview_animation` `anim_studio_*_inner`): focused-scene
  // session identity, revision CAS, clip validation messages, the
  // shared typed error projection, snapshot state shape. Real-
  // browser evidence lives in tests/webmcp-real-session.spec.ts;
  // this node proof pins the adapter accreditation logic against
  // Rust-shaped envelopes.
  {
    const animCatalog = WEBMCP_CATALOG.filter((entry) =>
      entry.toolName.startsWith("anim."),
    ).map((entry) => entry.toolName);
    eq(
      animCatalog,
      ["anim.clip_upsert", "anim.clip_list", "anim.marker_add", "anim.assign"],
      "795 catalog: exactly the four animation WebMCP tools (inventory order)",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "anim.clip_list")
        ?.requiredPermission,
      "project.read",
      "795 catalog: anim.clip_list is project.read",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "anim.clip_upsert")
        ?.requiredPermission,
      "project.external-write",
      "795 catalog: anim.clip_upsert requires external-write",
    );

    type FakeAnimClip = Record<string, unknown> & {
      name: string;
      frames: Array<Record<string, unknown>>;
      frame_duration_ms: number;
      markers: Array<{ name: string; elapsed_ms: number }>;
    };
    interface FakeAnimEntity {
      id: string;
      values: Record<string, unknown> | null;
    }
    const cloneAnim = <T>(value: T): T =>
      JSON.parse(JSON.stringify(value)) as T;
    const animSceneId = "t795-scene";
    let animMutations = 0;
    let animFocused = true;
    const animClips = new Map<string, FakeAnimClip>();
    const walkClip: FakeAnimClip = {
      name: "walk",
      atlas: "t795-atlas.png",
      frames: [
        { x: 0, y: 0, w: 64, h: 64 },
        { x: 64, y: 0, w: 64, h: 64 },
        { x: 128, y: 0, w: 64, h: 64 },
        { x: 192, y: 0, w: 64, h: 64 },
      ],
      frame_duration_ms: 400,
      loop: true,
      markers: [{ name: "step", elapsed_ms: 400 }],
    };
    animClips.set("walk", cloneAnim(walkClip));
    const animEntities: FakeAnimEntity[] = [
      {
        id: "t795-a",
        values: { asset: "t795-atlas.png", clip: "walk", clip_auto_play: true },
      },
      {
        id: "t795-b",
        values: {
          asset: "t795-atlas.png",
          clip: "walk",
          clip_auto_play: false,
        },
      },
      { id: "sign", values: null },
    ];
    const animRevisionOf = (): string => `${animSceneId}@${animMutations}`;
    const animDocState = (): Record<string, unknown> => ({
      version: "0.1",
      scene_id: animSceneId,
      name: animSceneId,
      entities: animEntities.map((entity) => ({
        id: entity.id,
        components:
          entity.values === null
            ? [{ type_id: "editor.Transform2D", values: {} }]
            : [
                {
                  type_id: "editor.Sprite2D",
                  values: cloneAnim(entity.values),
                },
              ],
      })),
      animation_clips: [...animClips.values()].map((clip) => cloneAnim(clip)),
    });
    const animError = (error: Record<string, unknown>): string =>
      JSON.stringify({ ok: false, error });
    const validateFakeClip = (clip: FakeAnimClip): string | null => {
      if (clip.name.trim().length === 0) {
        return "animation clip name must not be empty";
      }
      if (clip.frames.length === 0) {
        return `animation clip '${clip.name}' must define at least one frame`;
      }
      if (clip.frame_duration_ms === 0) {
        return `animation clip '${clip.name}' frame duration must be greater than zero`;
      }
      const cycle = clip.frame_duration_ms * clip.frames.length;
      const seen = new Set<string>();
      for (const marker of clip.markers) {
        if (marker.name.trim().length === 0) {
          return `animation clip '${clip.name}' has a marker with an empty name`;
        }
        if (seen.has(marker.name.trim())) {
          return `animation clip '${clip.name}' has duplicate marker '${marker.name.trim()}'`;
        }
        seen.add(marker.name.trim());
        if (marker.elapsed_ms >= cycle) {
          return `animation clip '${clip.name}' marker '${marker.name.trim()}' at ${marker.elapsed_ms} ms is outside the clip cycle (${cycle} ms)`;
        }
      }
      return null;
    };
    type AnimGuard = { before: string } | { refused: string };
    const animGuard = (
      expectedSceneId: string | null | undefined,
      expectedRevision: string | null | undefined,
    ): AnimGuard => {
      if (!animFocused) {
        return {
          refused: animError({
            code: "session_changed",
            message:
              "no scene is open in the graphic session; nothing was mutated",
            expected_scene_id: expectedSceneId ?? null,
            actual_scene_id: null,
          }),
        };
      }
      if (expectedSceneId != null && expectedSceneId !== animSceneId) {
        return {
          refused: animError({
            code: "session_changed",
            message:
              "graphic session changed: expected scene differs; nothing was mutated",
            expected_scene_id: expectedSceneId,
            actual_scene_id: animSceneId,
          }),
        };
      }
      const before = animRevisionOf();
      if (expectedRevision != null && expectedRevision !== before) {
        return {
          refused: animError({
            code: "revision_conflict",
            message:
              "animation studio revision conflict; refusing to overwrite",
            expected_revision: expectedRevision,
            actual_revision: before,
          }),
        };
      }
      return { before };
    };
    const animSuccess = (
      before: string,
      changedSection: string,
      includeSnapshot: boolean,
      extra: Record<string, unknown>,
    ): string => {
      animMutations += 1;
      const after = animRevisionOf();
      return JSON.stringify({
        ok: true,
        revision: after,
        scene_id: animSceneId,
        delta: {
          before_revision: before,
          after_revision: after,
          changed: [changedSection],
        },
        response_mode: includeSnapshot ? "snapshot" : "delta",
        ...extra,
        ...(includeSnapshot ? { state: animDocState() } : {}),
      });
    };
    const animBridge: WindowWithBridge = {
      get_anim_studio: () => {
        if (!animFocused) {
          return JSON.stringify({
            ok: true,
            scene_id: null,
            revision: null,
            clips: [],
          });
        }
        return JSON.stringify({
          ok: true,
          scene_id: animSceneId,
          revision: animRevisionOf(),
          clips: [...animClips.values()].map((clip) => cloneAnim(clip)),
        });
      },
      anim_studio_upsert_clip: (
        clipJson: string,
        expectedSceneId?: string | null,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = animGuard(expectedSceneId, expectedRevision);
        if ("refused" in guard) return guard.refused;
        let clip: FakeAnimClip;
        try {
          clip = JSON.parse(clipJson) as FakeAnimClip;
        } catch (error) {
          return animError({
            code: "invalid_input",
            message: `--clip is not an AnimationClip: ${String(error)}`,
          });
        }
        const problem = validateFakeClip(clip);
        if (problem !== null) {
          return animError({ code: "invalid_input", message: problem });
        }
        const previous = animClips.get(clip.name) ?? null;
        if (
          previous !== null &&
          JSON.stringify(previous) === JSON.stringify(clip)
        ) {
          return animError({
            code: "effect_no_op",
            message:
              "anim.clip_upsert made no change: the document is unchanged; nothing was committed",
          });
        }
        animClips.set(clip.name, cloneAnim(clip));
        return animSuccess(
          guard.before,
          "animation_clips",
          includeSnapshot ?? false,
          {
            clip: cloneAnim(clip),
            previous_clip: previous === null ? null : cloneAnim(previous),
          },
        );
      },
      anim_studio_marker_add: (
        clipName: string,
        markerName: string,
        elapsedMs: number,
        expectedSceneId?: string | null,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = animGuard(expectedSceneId, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const existing = animClips.get(clipName);
        if (!existing) {
          return animError({
            code: "not_found",
            message: `scene not found: ${clipName}`,
          });
        }
        const updated = cloneAnim(existing);
        updated.markers.push({ name: markerName, elapsed_ms: elapsedMs });
        const problem = validateFakeClip(updated);
        if (problem !== null) {
          return animError({ code: "invalid_input", message: problem });
        }
        animClips.set(clipName, updated);
        return animSuccess(
          guard.before,
          "animation_clips",
          includeSnapshot ?? false,
          {
            clip: cloneAnim(updated),
            marker: { name: markerName, elapsed_ms: elapsedMs },
          },
        );
      },
      anim_studio_assign: (
        entityId: string,
        clipName: string,
        autoPlay: boolean,
        expectedSceneId?: string | null,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = animGuard(expectedSceneId, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const trimmed = clipName.trim();
        const target = trimmed.length === 0 ? null : trimmed;
        if (target !== null && !animClips.has(target)) {
          return animError({
            code: "not_found",
            message: `scene not found: ${target}`,
          });
        }
        const entity = animEntities.find((c) => c.id === entityId);
        if (!entity) {
          return animError({
            code: "not_found",
            message: `scene not found: ${entityId}`,
          });
        }
        if (entity.values === null) {
          return animError({
            code: "invalid_input",
            message: `entity '${entityId}' has no editor.Sprite2D component`,
          });
        }
        const previousClip = (entity.values.clip as string | undefined) ?? null;
        const previousAutoPlay =
          (entity.values.clip_auto_play as boolean | undefined) ?? null;
        if (
          previousClip === target &&
          (target === null || previousAutoPlay === autoPlay)
        ) {
          return animError({
            code: "effect_no_op",
            message:
              "anim.assign made no change: the document is unchanged; nothing was committed",
          });
        }
        if (target === null) {
          delete entity.values.clip;
          delete entity.values.clip_auto_play;
        } else {
          entity.values.clip = target;
          entity.values.clip_auto_play = autoPlay;
        }
        return animSuccess(guard.before, "entities", includeSnapshot ?? false, {
          entity_id: entityId,
          clip: target,
          clip_auto_play: target === null ? null : autoPlay,
          previous_clip: previousClip,
          previous_clip_auto_play: previousAutoPlay,
        });
      },
    };

    const animGateway = createEditorGateway(animBridge);
    const animClient = new FakeModelContext();
    const animAdapter = createWebMcpAdapter({
      gateway: animGateway,
      modelContext: animClient,
    });
    eq(animAdapter.register(), true, "795 adapter: registration ok");
    check(
      animClient.tools.has("anim.clip_list") &&
        animClient.tools.has("anim.clip_upsert") &&
        animClient.tools.has("anim.marker_add") &&
        animClient.tools.has("anim.assign"),
      "795 adapter: four animation tools registered",
    );
    // AC3 permission, identified by channel: describe exposes the
    // passport permission each animation tool requires (advisory on
    // WebMCP; enforcement is the MCP server's --read-only gate).
    const describedList = await animClient.executeTool("describe", {
      id: "anim.clip_list",
    });
    eq(describedList.ok, true, "795 describe list: ok");
    eq(describedList.effect, "read", "795 describe list: read effect");
    eq(
      describedList.required_permission,
      "project.read",
      "795 describe list: project.read permission",
    );
    const describedAssign = await animClient.executeTool("describe", {
      id: "anim.assign",
    });
    eq(
      describedAssign.required_permission,
      "project.external-write",
      "795 describe assign: project.external-write permission",
    );
    check(
      !animClient.tools.has("anim.clip_remove") &&
        !animClient.tools.has("anim.clip_rename") &&
        !animClient.tools.has("anim.marker_remove"),
      "795 adapter: clip_remove/clip_rename/marker_remove stay on GUI/CLI/MCP channels",
    );

    // Initial read: the shared clip both entities are bound to.
    const listed = await animClient.executeTool("anim.clip_list", {});
    eq(listed.ok, true, "795 clip_list: ok");
    eq(listed.scene_id, animSceneId, "795 clip_list: scene identity");
    eq(listed.revision, "t795-scene@0", "795 clip_list: session revision");
    const listedClips = listed.clips as Record<string, unknown>[];
    eq(listedClips.length, 1, "795 clip_list: one clip");
    eq(listedClips[0].name, "walk", "795 clip_list: shared clip name");
    const walkFromList = cloneAnim(listedClips[0]) as FakeAnimClip;

    // clip_list session guard: another scene identity refuses typed.
    const wrongListSession = await animClient.executeTool("anim.clip_list", {
      expected_scene_id: "other-scene",
    });
    eq(wrongListSession.ok, false, "795 clip_list wrong session: refused");
    eq(
      (wrongListSession.error as Record<string, unknown>).cause,
      "session_changed",
      "795 clip_list wrong session: typed session_changed",
    );
    eq(
      (wrongListSession.error as Record<string, unknown>).actual_scene_id,
      animSceneId,
      "795 clip_list wrong session: actual scene named",
    );

    // AC1 rename flow: upsert the shared clip under its new name,
    // add its second marker, and re-assign both entities — each
    // step chained on the revision the previous envelope returned.
    const runClip: FakeAnimClip = { ...walkFromList, name: "run" };
    const upserted = await animClient.executeTool("anim.clip_upsert", {
      clip: runClip,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@0",
      include_snapshot: true,
    });
    eq(upserted.ok, true, "795 upsert run: ok");
    eq(
      (upserted.clip as Record<string, unknown>).name,
      "run",
      "795 upsert run: clip echo names the renamed clip",
    );
    eq(upserted.previous_clip, null, "795 upsert run: no previous clip");
    eq(
      (upserted.delta as Record<string, unknown>).changed,
      ["animation_clips"],
      "795 upsert run: delta names the animation_clips section",
    );
    const upsertSnapshotClips = (
      upserted.scene_state as Record<string, unknown>
    ).animation_clips as Record<string, unknown>[];
    check(
      upsertSnapshotClips.some((clip) => clip.name === "run"),
      "795 upsert run: snapshot shows the renamed clip",
    );
    eq(upserted.revision, "t795-scene@1", "795 upsert run: revision moved");

    const marked = await animClient.executeTool("anim.marker_add", {
      clip_name: "run",
      name: "beat",
      elapsed_ms: 1200,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@1",
      include_snapshot: true,
    });
    eq(marked.ok, true, "795 marker_add beat: ok");
    eq(
      (marked.marker as Record<string, unknown>).name,
      "beat",
      "795 marker_add beat: marker echo",
    );
    eq(marked.revision, "t795-scene@2", "795 marker_add beat: revision moved");

    const assignedA = await animClient.executeTool("anim.assign", {
      entity_id: "t795-a",
      clip_name: "run",
      auto_play: true,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@2",
    });
    eq(assignedA.ok, true, "795 assign a: ok");
    eq(assignedA.clip, "run", "795 assign a: binding echo");
    eq(assignedA.previous_clip, "walk", "795 assign a: previous binding named");
    eq(
      (assignedA.delta as Record<string, unknown>).changed,
      ["entities"],
      "795 assign a: delta names the entities section",
    );
    const assignedB = await animClient.executeTool("anim.assign", {
      entity_id: "t795-b",
      clip_name: "run",
      auto_play: false,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@3",
      include_snapshot: true,
    });
    eq(assignedB.ok, true, "795 assign b: ok");
    const snapshotEntities = (assignedB.scene_state as Record<string, unknown>)
      .entities as Record<string, unknown>[];
    const snapshotValues = (id: string): Record<string, unknown> => {
      const entity = snapshotEntities.find((c) => c.id === id);
      const components = entity?.components as Record<string, unknown>[];
      return (components[0].values as Record<string, unknown>) ?? {};
    };
    eq(
      snapshotValues("t795-a").clip,
      "run",
      "795 assign b snapshot: a bound to run",
    );
    eq(
      snapshotValues("t795-b").clip_auto_play,
      false,
      "795 assign b snapshot: b auto_play written",
    );
    eq(assignedB.revision, "t795-scene@4", "795 assign b: revision moved");

    const relisted = await animClient.executeTool("anim.clip_list", {});
    const relistedClips = relisted.clips as Record<string, unknown>[];
    const relistedRun = relistedClips.find((clip) => clip.name === "run");
    eq(
      relistedRun?.markers,
      [
        { name: "step", elapsed_ms: 400 },
        { name: "beat", elapsed_ms: 1200 },
      ],
      "795 relist: run carries both markers in authored order",
    );

    // AC3 stale revision: the pre-rename revision is caducada.
    const stale = await animClient.executeTool("anim.marker_add", {
      clip_name: "run",
      name: "late",
      elapsed_ms: 100,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@0",
    });
    eq(stale.ok, false, "795 stale marker_add: refused");
    eq(
      (stale.error as Record<string, unknown>).cause,
      "revision_conflict",
      "795 stale marker_add: typed revision_conflict",
    );

    // AC3 session change: another scene identity refuses typed
    // session_changed and mutates nothing.
    const wrongSession = await animClient.executeTool("anim.assign", {
      entity_id: "t795-a",
      clip_name: "walk",
      expected_scene_id: "other-scene",
      expected_revision: "t795-scene@4",
    });
    eq(wrongSession.ok, false, "795 wrong-session assign: refused");
    eq(
      (wrongSession.error as Record<string, unknown>).cause,
      "session_changed",
      "795 wrong-session assign: typed session_changed",
    );
    const afterWrong = await animClient.executeTool("anim.clip_list", {});
    eq(
      afterWrong.revision,
      "t795-scene@4",
      "795 wrong-session assign: revision unchanged",
    );

    // Domain rejections keep the native typed causes/messages.
    const unknownClip = await animClient.executeTool("anim.marker_add", {
      clip_name: "ghost",
      name: "beat",
      elapsed_ms: 100,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
    });
    eq(unknownClip.ok, false, "795 marker_add unknown clip: refused");
    eq(
      (unknownClip.error as Record<string, unknown>).cause,
      "not_found",
      "795 marker_add unknown clip: typed not_found",
    );
    eq(
      (unknownClip.error as Record<string, unknown>).message,
      "scene not found: ghost",
      "795 marker_add unknown clip: native message",
    );
    const outsideCycle = await animClient.executeTool("anim.marker_add", {
      clip_name: "run",
      name: "late",
      elapsed_ms: 1600,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
    });
    eq(outsideCycle.ok, false, "795 marker_add outside cycle: refused");
    eq(
      (outsideCycle.error as Record<string, unknown>).cause,
      "invalid_input",
      "795 marker_add outside cycle: typed invalid_input",
    );
    check(
      String((outsideCycle.error as Record<string, unknown>).message).includes(
        "outside the clip cycle (1600 ms)",
      ),
      "795 marker_add outside cycle: validate message names the cycle",
    );
    const unknownAssign = await animClient.executeTool("anim.assign", {
      entity_id: "t795-a",
      clip_name: "ghost",
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
    });
    eq(unknownAssign.ok, false, "795 assign unknown clip: refused");
    eq(
      (unknownAssign.error as Record<string, unknown>).cause,
      "not_found",
      "795 assign unknown clip: typed not_found",
    );
    const invalidUpsert = await animClient.executeTool("anim.clip_upsert", {
      clip: { ...runClip, frames: [] },
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
    });
    eq(invalidUpsert.ok, false, "795 upsert invalid clip: refused");
    eq(
      (invalidUpsert.error as Record<string, unknown>).code,
      "invalid_input",
      "795 upsert invalid clip: invalid_input code",
    );

    // Identical upsert: effect_no_op, never a confirmed change.
    const noopRun = (
      (await animClient.executeTool("anim.clip_list", {})).clips as Record<
        string,
        unknown
      >[]
    ).find((clip) => clip.name === "run");
    const noop = await animClient.executeTool("anim.clip_upsert", {
      clip: noopRun,
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
    });
    eq(noop.ok, false, "795 identical upsert: refused");
    eq(
      (noop.error as Record<string, unknown>).cause,
      "effect_no_op",
      "795 identical upsert: typed effect_no_op",
    );

    // Clear: omitting clip_name removes both binding keys.
    const cleared = await animClient.executeTool("anim.assign", {
      entity_id: "t795-a",
      expected_scene_id: animSceneId,
      expected_revision: "t795-scene@4",
      include_snapshot: true,
    });
    eq(cleared.ok, true, "795 assign clear: ok");
    eq(cleared.clip, null, "795 assign clear: clip echo null");
    eq(cleared.clip_auto_play, null, "795 assign clear: auto_play echo null");
    const clearedEntities = (cleared.scene_state as Record<string, unknown>)
      .entities as Record<string, unknown>[];
    const clearedA = clearedEntities.find((c) => c.id === "t795-a");
    const clearedValues = (clearedA?.components as Record<string, unknown>[])[0]
      .values as Record<string, unknown>;
    check(
      !("clip" in clearedValues) && !("clip_auto_play" in clearedValues),
      "795 assign clear: snapshot binding keys removed",
    );

    // Missing export and malformed bridge replies are never ok.
    const noAnimClient = new FakeModelContext();
    const noAnimAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({} as WindowWithBridge),
      modelContext: noAnimClient,
    });
    noAnimAdapter.register();
    const missingExport = await noAnimClient.executeTool("anim.assign", {
      entity_id: "t795-a",
      clip_name: "run",
    });
    eq(missingExport.ok, false, "795 missing export assign: refused");
    eq(
      (missingExport.error as Record<string, unknown>).cause,
      "export_not_available",
      "795 missing export assign: typed export_not_available",
    );
    noAnimAdapter.dispose();

    const malformedAnimClient = new FakeModelContext();
    const malformedAnimAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({
        ...animBridge,
        anim_studio_marker_add: () => "not json",
      }),
      modelContext: malformedAnimClient,
    });
    malformedAnimAdapter.register();
    const malformedAnim = await malformedAnimClient.executeTool(
      "anim.marker_add",
      { clip_name: "run", name: "x", elapsed_ms: 1 },
    );
    eq(malformedAnim.ok, false, "795 malformed marker_add: never ok");
    eq(
      (malformedAnim.error as Record<string, unknown>).cause,
      "malformed_anim_result",
      "795 malformed marker_add: typed malformed_anim_result",
    );
    malformedAnimAdapter.dispose();

    // No scene focused: clip_list refuses typed session_changed
    // with an explicit null actual scene (never an empty success).
    animFocused = false;
    const noScene = await animClient.executeTool("anim.clip_list", {});
    eq(noScene.ok, false, "795 clip_list no scene: refused");
    eq(
      (noScene.error as Record<string, unknown>).cause,
      "session_changed",
      "795 clip_list no scene: typed session_changed",
    );
    eq(
      (noScene.error as Record<string, unknown>).actual_scene_id,
      null,
      "795 clip_list no scene: actual scene null",
    );
    animFocused = true;

    animAdapter.dispose();
  }

  // ── TASK-797: logic lane (logic.open / logic.validate /
  // logic.apply_command / logic.bind) over the open graphic
  // session. The fake bridge below mirrors the Rust logic lane
  // semantics (`logic_lane`): catalog target resolution,
  // focused-graph session identity, graph + scene revision CAS,
  // the shared LogicPublicError projection messages, and the
  // editor.LogicBinding write. Real-browser evidence lives in
  // tests/webmcp-real-session.spec.ts; this node proof pins the
  // adapter accreditation logic against Rust-shaped envelopes.
  {
    const logicCatalog = WEBMCP_CATALOG.filter((entry) =>
      entry.toolName.startsWith("logic."),
    ).map((entry) => entry.toolName);
    eq(
      logicCatalog,
      ["logic.open", "logic.validate", "logic.apply_command", "logic.bind"],
      "797 catalog: exactly the four logic WebMCP tools (inventory order)",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "logic.open")
        ?.requiredPermission,
      "project.read",
      "797 catalog: logic.open is project.read",
    );
    eq(
      WEBMCP_CATALOG.find((entry) => entry.toolName === "logic.apply_command")
        ?.requiredPermission,
      "project.external-write",
      "797 catalog: logic.apply_command requires external-write",
    );
    check(
      !WEBMCP_CATALOG.some((entry) =>
        [
          "logic.create",
          "logic.list",
          "logic.node_types",
          "logic.add_node",
          "logic.remove_node",
          "logic.set_node_field",
          "logic.connect",
          "logic.disconnect",
          "logic.unbind",
        ].includes(entry.toolName),
      ),
      "797 catalog: remaining logic ops stay off the WebMCP surface",
    );

    interface FakeLogicNode {
      node_id: string;
      role: string;
      node_type_id: string;
      field_values: Record<string, unknown>;
    }
    interface FakeLogicEdge {
      from_node: string;
      from_port: string;
      to_node: string;
      to_port: string;
    }
    interface FakeLogicDoc {
      asset_id: string;
      logical_path: string;
      version: number;
      mutations: number;
      nodes: FakeLogicNode[];
      edges: FakeLogicEdge[];
    }
    interface FakeLogicComponent {
      type_id: string;
      values: Record<string, unknown>;
    }
    interface FakeLogicEntity {
      id: string;
      components: FakeLogicComponent[];
    }
    const logicDocs = new Map<string, FakeLogicDoc>();
    const seedLogicDoc = (path: string, assetId: string): void => {
      logicDocs.set(path, {
        asset_id: assetId,
        logical_path: path,
        version: 1,
        mutations: 0,
        nodes: [],
        edges: [],
      });
    };
    seedLogicDoc("logic/a797", "lga_a797");
    seedLogicDoc("logic/b797", "lga_b797");
    let focusedLogicPath: string | null = null;
    const logicScene = {
      scene_id: "t797-scene",
      mutations: 0,
      entities: [
        { id: "t797-actor", components: [] as FakeLogicComponent[] },
        { id: "t797-bystander", components: [] as FakeLogicComponent[] },
      ] as FakeLogicEntity[],
    };
    const logicGraphRevisionOf = (doc: FakeLogicDoc): string =>
      `${doc.asset_id}@${doc.mutations}`;
    const logicSceneRevisionOf = (): string =>
      `${logicScene.scene_id}@${logicScene.mutations}`;
    const normalizeLogicPath = (path: string): string =>
      path
        .trim()
        .toLowerCase()
        .replace(/\\/g, "/")
        .replace(/\/{2,}/g, "/")
        .replace(/^\/+|\/+$/g, "");
    const logicGraphSummary = (doc: FakeLogicDoc): Record<string, unknown> => ({
      asset_id: doc.asset_id,
      logical_path: doc.logical_path,
      version: doc.version,
      builtin: false,
      node_count: doc.nodes.length,
      edge_count: doc.edges.length,
    });
    const logicGraphState = (doc: FakeLogicDoc): Record<string, unknown> => ({
      asset_id: doc.asset_id,
      logical_path: doc.logical_path,
      version: doc.version,
      builtin: false,
      nodes: doc.nodes.map((node) => ({ ...node })),
      edges: doc.edges.map((edge) => ({ ...edge })),
    });
    const logicSceneState = (): Record<string, unknown> => ({
      scene_id: logicScene.scene_id,
      entities: logicScene.entities.map((entity) => ({
        id: entity.id,
        components: entity.components.map((component) => ({
          ...component,
          values: { ...component.values },
        })),
      })),
    });
    const logicError = (error: Record<string, unknown>): string =>
      JSON.stringify({ ok: false, error });
    const logicFocused = (): FakeLogicDoc | undefined =>
      focusedLogicPath === null ? undefined : logicDocs.get(focusedLogicPath);
    const logicGraphGuard = (
      logicalPath: string,
      expectedRevision: string | null | undefined,
    ): { doc: FakeLogicDoc; before: string } | { refused: string } => {
      const requested = normalizeLogicPath(logicalPath);
      const focused = logicFocused();
      if (!focused || focused.logical_path !== requested) {
        return {
          refused: logicError({
            code: "session_changed",
            message:
              "graphic session changed: focused graph differs; nothing was mutated",
            expected_logical_path: requested,
            actual_logical_path: focused?.logical_path ?? null,
            actual_asset_id: focused?.asset_id ?? null,
          }),
        };
      }
      const before = logicGraphRevisionOf(focused);
      if (expectedRevision != null && expectedRevision !== before) {
        return {
          refused: logicError({
            code: "revision_conflict",
            message: "logic graph revision conflict; refusing to overwrite",
            expected_revision: expectedRevision,
            actual_revision: before,
          }),
        };
      }
      return { doc: focused, before };
    };

    const logicBridge: WindowWithBridge = {
      open_logic_graph_asset: (assetId: string) => {
        const doc = [...logicDocs.values()].find(
          (candidate) => candidate.asset_id === assetId,
        );
        if (!doc) throw new Error(`Logic graph not found: ${assetId}`);
        focusedLogicPath = doc.logical_path;
        return JSON.stringify(logicGraphState(doc));
      },
      get_logic_studio: () => {
        const doc = logicFocused();
        return JSON.stringify({
          ok: true,
          scene_id: logicScene.scene_id,
          scene_revision: logicSceneRevisionOf(),
          graph: doc ? logicGraphSummary(doc) : null,
          graph_revision: doc ? logicGraphRevisionOf(doc) : null,
        });
      },
      logic_studio_open_target: (logicalPath: string) => {
        const normalized = normalizeLogicPath(logicalPath);
        const doc = logicDocs.get(normalized);
        if (!doc) {
          return logicError({
            code: "not_found",
            message: `scene not found: logic_graphs/${normalized}.logic.json`,
          });
        }
        return JSON.stringify({
          ok: true,
          asset_id: doc.asset_id,
          logical_path: doc.logical_path,
          builtin: false,
        });
      },
      logic_studio_apply_command: (
        logicalPath: string,
        commandJson: string,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = logicGraphGuard(logicalPath, expectedRevision);
        if ("refused" in guard) return guard.refused;
        const { doc, before } = guard;
        let command: Record<string, unknown>;
        try {
          command = JSON.parse(commandJson) as Record<string, unknown>;
        } catch {
          return logicError({
            code: "invalid_input",
            message: "--command-json is not a LogicCommand: snork",
          });
        }
        let inverse: Record<string, unknown> = { type: "Batch" };
        if (command.type === "AddNode") {
          const nodeId = String(command.node_id);
          if (doc.nodes.some((node) => node.node_id === nodeId)) {
            return logicError({
              code: "already_exists",
              message: `scene already exists: ${nodeId}`,
            });
          }
          doc.nodes.push({
            node_id: nodeId,
            role: String(command.role ?? "sensor"),
            node_type_id: String(command.node_type_id ?? ""),
            field_values: (command.field_values ?? {}) as Record<
              string,
              unknown
            >,
          });
          inverse = { type: "RemoveNode", node_id: nodeId };
        } else if (command.type === "RemoveNode") {
          const nodeId = String(command.node_id);
          const index = doc.nodes.findIndex((node) => node.node_id === nodeId);
          if (index < 0) {
            return logicError({
              code: "not_found",
              message: `scene not found: ${nodeId}`,
            });
          }
          doc.nodes.splice(index, 1);
          inverse = { type: "AddNode", node_id: nodeId };
        } else if (command.type === "SetNodeField") {
          const node = doc.nodes.find(
            (candidate) => candidate.node_id === command.node_id,
          );
          if (!node) {
            return logicError({
              code: "not_found",
              message: `scene not found: ${String(command.node_id)}`,
            });
          }
          const fieldPath = Array.isArray(command.field_path)
            ? (command.field_path as string[])
            : [];
          const key = fieldPath[fieldPath.length - 1] ?? "";
          const oldValue = node.field_values[key];
          if (JSON.stringify(oldValue) === JSON.stringify(command.value)) {
            return logicError({
              code: "effect_no_op",
              message:
                "logic.apply_command made no change: the logic graph is unchanged; nothing was committed",
            });
          }
          node.field_values[key] = command.value;
          inverse = {
            type: "SetNodeField",
            node_id: node.node_id,
            field_path: fieldPath,
            value: oldValue ?? null,
          };
        } else if (command.type === "ConnectPorts") {
          const hasNode = (nodeId: unknown): boolean =>
            doc.nodes.some((node) => node.node_id === nodeId);
          if (!hasNode(command.from_node)) {
            return logicError({
              code: "not_found",
              message: `scene not found: ${String(command.from_node)}`,
            });
          }
          if (!hasNode(command.to_node)) {
            return logicError({
              code: "not_found",
              message: `scene not found: ${String(command.to_node)}`,
            });
          }
          const edge = {
            from_node: String(command.from_node),
            from_port: String(command.from_port),
            to_node: String(command.to_node),
            to_port: String(command.to_port),
          };
          if (
            !doc.edges.some(
              (candidate) =>
                candidate.from_node === edge.from_node &&
                candidate.from_port === edge.from_port &&
                candidate.to_node === edge.to_node &&
                candidate.to_port === edge.to_port,
            )
          ) {
            doc.edges.push(edge);
          }
          inverse = { type: "DisconnectPorts", ...edge };
        } else {
          return logicError({
            code: "invalid_input",
            message: "--command-json is not a LogicCommand: unknown type",
          });
        }
        doc.mutations += 1;
        const after = logicGraphRevisionOf(doc);
        return JSON.stringify({
          ok: true,
          revision: after,
          asset_id: doc.asset_id,
          logical_path: doc.logical_path,
          version: doc.version,
          node_count: doc.nodes.length,
          edge_count: doc.edges.length,
          delta: {
            before_revision: before,
            after_revision: after,
            changed: ["logic_graph"],
          },
          response_mode: includeSnapshot ? "snapshot" : "delta",
          inverse,
          ...(includeSnapshot ? { state: logicGraphState(doc) } : {}),
        });
      },
      logic_studio_validate: (logicalPath: string) => {
        const guard = logicGraphGuard(logicalPath, null);
        if ("refused" in guard) return guard.refused;
        return JSON.stringify({
          ok: true,
          logical_path: guard.doc.logical_path,
          asset_id: guard.doc.asset_id,
          valid: true,
          issues: [],
        });
      },
      logic_studio_bind: (
        entityId: string,
        logicalPath: string,
        expectedSceneId?: string | null,
        expectedRevision?: string | null,
        includeSnapshot?: boolean,
      ) => {
        const guard = logicGraphGuard(logicalPath, null);
        if ("refused" in guard) return guard.refused;
        const { doc } = guard;
        if (
          expectedSceneId != null &&
          expectedSceneId !== logicScene.scene_id
        ) {
          return logicError({
            code: "session_changed",
            message:
              "graphic session changed: expected scene differs; nothing was mutated",
            expected_scene_id: expectedSceneId,
            actual_scene_id: logicScene.scene_id,
          });
        }
        const before = logicSceneRevisionOf();
        if (expectedRevision != null && expectedRevision !== before) {
          return logicError({
            code: "revision_conflict",
            message: "scene revision conflict; refusing to overwrite",
            expected_revision: expectedRevision,
            actual_revision: before,
          });
        }
        const entity = logicScene.entities.find(
          (candidate) => candidate.id === entityId,
        );
        if (!entity) {
          return logicError({
            code: "not_found",
            message: `scene not found: ${entityId}`,
          });
        }
        const existing = entity.components.find(
          (component) => component.type_id === "editor.LogicBinding",
        );
        const component: FakeLogicComponent = {
          type_id: "editor.LogicBinding",
          values: { asset_id: doc.asset_id, version: doc.version },
        };
        if (
          existing &&
          existing.values.asset_id === component.values.asset_id &&
          existing.values.version === component.values.version
        ) {
          return logicError({
            code: "effect_no_op",
            message:
              "logic.bind made no change: the entity already binds this graph at this version; nothing was committed",
          });
        }
        const previous = existing ?? null;
        if (existing) {
          existing.values = { ...component.values };
        } else {
          entity.components.push(component);
        }
        logicScene.mutations += 1;
        const after = logicSceneRevisionOf();
        return JSON.stringify({
          ok: true,
          revision: after,
          scene_id: logicScene.scene_id,
          entity_id: entityId,
          delta: {
            before_revision: before,
            after_revision: after,
            changed: ["entities"],
          },
          response_mode: includeSnapshot ? "snapshot" : "delta",
          component,
          previous_component: previous,
          ...(includeSnapshot ? { state: logicSceneState() } : {}),
        });
      },
    };

    const logicGateway = createEditorGateway(logicBridge);
    const logicClient = new FakeModelContext();
    const logicAdapter = createWebMcpAdapter({
      gateway: logicGateway,
      modelContext: logicClient,
    });
    eq(logicAdapter.register(), true, "797 adapter: registration ok");
    check(
      logicClient.tools.has("logic.open") &&
        logicClient.tools.has("logic.validate") &&
        logicClient.tools.has("logic.apply_command") &&
        logicClient.tools.has("logic.bind"),
      "797 adapter: four logic tools registered",
    );

    // AC3 permission, identified by channel: describe exposes the
    // passport permission each logic tool requires (advisory on
    // WebMCP; enforcement is the MCP server's --read-only gate).
    const describedOpenTool = await logicClient.executeTool("describe", {
      id: "logic.open",
    });
    eq(describedOpenTool.ok, true, "797 describe open: ok");
    eq(describedOpenTool.effect, "read", "797 describe open: read effect");
    eq(
      describedOpenTool.required_permission,
      "project.read",
      "797 describe open: project.read permission",
    );
    eq(
      describedOpenTool.webmcp_tool,
      "logic.open",
      "797 describe open: webmcp tool name",
    );
    for (const logicTool of ["logic.apply_command", "logic.bind"]) {
      const described = await logicClient.executeTool("describe", {
        id: logicTool,
      });
      eq(described.ok, true, `797 describe ${logicTool}: ok`);
      eq(
        described.effect,
        "external-write",
        `797 describe ${logicTool}: external-write effect`,
      );
      eq(
        described.required_permission,
        "project.external-write",
        `797 describe ${logicTool}: project.external-write permission`,
      );
      eq(
        described.webmcp_tool,
        logicTool,
        `797 describe ${logicTool}: webmcp tool name`,
      );
    }

    // Unknown logical path: typed not_found naming the store path.
    const missingOpen = await logicClient.executeTool("logic.open", {
      logical_path: "logic/missing797",
    });
    eq(missingOpen.ok, false, "797 open missing: refused");
    eq(
      (missingOpen.error as Record<string, unknown>).code,
      "not_found",
      "797 open missing: not_found code",
    );
    eq(
      (missingOpen.error as Record<string, unknown>).cause,
      "not_found",
      "797 open missing: typed not_found cause",
    );
    eq(
      (missingOpen.error as Record<string, unknown>).message,
      "scene not found: logic_graphs/logic/missing797.logic.json",
      "797 open missing: native store-path message",
    );

    // AC1 flow: open A, author the movement rule through three
    // guarded applies, validate, then bind to the actor only.
    const opened = await logicClient.executeTool("logic.open", {
      logical_path: "logic/a797",
    });
    eq(opened.ok, true, "797 open A: ok");
    eq(opened.revision, "lga_a797@0", "797 open A: graph revision");
    eq(opened.scene_id, "t797-scene", "797 open A: scene identity");
    eq(opened.scene_revision, "t797-scene@0", "797 open A: scene revision");
    eq(
      (opened.graph as Record<string, unknown>).node_count,
      0,
      "797 open A: empty graph summary",
    );

    const addSensor = JSON.stringify({
      type: "AddNode",
      node_id: "sensor_move_right",
      role: "sensor",
      node_type_id: "sensor.key_pressed",
      field_values: { key: "ArrowRight" },
      controller_id: null,
    });
    const appliedSensor = await logicClient.executeTool("logic.apply_command", {
      logical_path: "logic/a797",
      command_json: addSensor,
      expected_revision: "lga_a797@0",
      include_snapshot: true,
    });
    eq(appliedSensor.ok, true, "797 apply sensor: ok");
    eq(appliedSensor.revision, "lga_a797@1", "797 apply sensor: revision");
    eq(
      (appliedSensor.inverse as Record<string, unknown>).type,
      "RemoveNode",
      "797 apply sensor: inverse echo",
    );
    eq(
      (
        (appliedSensor.graph_state as Record<string, unknown>).nodes as Record<
          string,
          unknown
        >[]
      ).length,
      1,
      "797 apply sensor: snapshot carries the node",
    );

    const duplicate = await logicClient.executeTool("logic.apply_command", {
      logical_path: "logic/a797",
      command_json: addSensor,
      expected_revision: "lga_a797@1",
    });
    eq(duplicate.ok, false, "797 duplicate node: refused");
    eq(
      (duplicate.error as Record<string, unknown>).cause,
      "already_exists",
      "797 duplicate node: typed already_exists",
    );
    eq(
      (duplicate.error as Record<string, unknown>).message,
      "scene already exists: sensor_move_right",
      "797 duplicate node: native message",
    );

    const staleApply = await logicClient.executeTool("logic.apply_command", {
      logical_path: "logic/a797",
      command_json: addSensor,
      expected_revision: "lga_a797@0",
    });
    eq(staleApply.ok, false, "797 stale apply: refused");
    eq(
      (staleApply.error as Record<string, unknown>).cause,
      "revision_conflict",
      "797 stale apply: typed revision_conflict",
    );
    eq(
      (staleApply.error as Record<string, unknown>).actual_revision,
      "lga_a797@1",
      "797 stale apply: actual revision carried",
    );

    const appliedActuator = await logicClient.executeTool(
      "logic.apply_command",
      {
        logical_path: "logic/a797",
        command_json: JSON.stringify({
          type: "AddNode",
          node_id: "actuator_move_right",
          role: "actuator",
          node_type_id: "actuator.set_velocity",
          field_values: { direction: "right", speed: 220 },
          controller_id: null,
        }),
        expected_revision: "lga_a797@1",
      },
    );
    eq(appliedActuator.ok, true, "797 apply actuator: ok");
    eq(appliedActuator.revision, "lga_a797@2", "797 apply actuator: revision");

    const appliedEdge = await logicClient.executeTool("logic.apply_command", {
      logical_path: "logic/a797",
      command_json: JSON.stringify({
        type: "ConnectPorts",
        from_node: "sensor_move_right",
        from_port: "pressed",
        to_node: "actuator_move_right",
        to_port: "trigger",
      }),
      expected_revision: "lga_a797@2",
      include_snapshot: true,
    });
    eq(appliedEdge.ok, true, "797 apply edge: ok");
    eq(
      (
        (appliedEdge.graph_state as Record<string, unknown>).edges as Record<
          string,
          unknown
        >[]
      ).length,
      1,
      "797 apply edge: snapshot carries the edge",
    );

    const validated = await logicClient.executeTool("logic.validate", {
      logical_path: "logic/a797",
    });
    eq(validated.ok, true, "797 validate: ok");
    eq(validated.valid, true, "797 validate: movement rule is valid");
    eq(validated.issues, [], "797 validate: no issues");

    const wrongGraphValidate = await logicClient.executeTool("logic.validate", {
      logical_path: "logic/b797",
    });
    eq(wrongGraphValidate.ok, false, "797 validate wrong graph: refused");
    eq(
      (wrongGraphValidate.error as Record<string, unknown>).cause,
      "session_changed",
      "797 validate wrong graph: typed session_changed",
    );

    // AC3 bind refusals mutate nothing: wrong scene, stale scene
    // revision and unknown entity all refuse before the real bind.
    const wrongSceneBind = await logicClient.executeTool("logic.bind", {
      entity_id: "t797-actor",
      logical_path: "logic/a797",
      expected_scene_id: "other-scene",
      expected_revision: "t797-scene@0",
    });
    eq(wrongSceneBind.ok, false, "797 bind wrong scene: refused");
    eq(
      (wrongSceneBind.error as Record<string, unknown>).cause,
      "session_changed",
      "797 bind wrong scene: typed session_changed",
    );
    eq(
      (wrongSceneBind.error as Record<string, unknown>).actual_scene_id,
      "t797-scene",
      "797 bind wrong scene: actual scene carried",
    );

    const staleBind = await logicClient.executeTool("logic.bind", {
      entity_id: "t797-actor",
      logical_path: "logic/a797",
      expected_scene_id: "t797-scene",
      expected_revision: "t797-scene@9",
    });
    eq(staleBind.ok, false, "797 bind stale scene revision: refused");
    eq(
      (staleBind.error as Record<string, unknown>).cause,
      "revision_conflict",
      "797 bind stale scene revision: typed revision_conflict",
    );

    const unknownEntityBind = await logicClient.executeTool("logic.bind", {
      entity_id: "no_such_actor",
      logical_path: "logic/a797",
      expected_scene_id: "t797-scene",
      expected_revision: "t797-scene@0",
    });
    eq(unknownEntityBind.ok, false, "797 bind unknown entity: refused");
    eq(
      (unknownEntityBind.error as Record<string, unknown>).cause,
      "not_found",
      "797 bind unknown entity: typed not_found",
    );
    eq(
      (unknownEntityBind.error as Record<string, unknown>).message,
      "scene not found: no_such_actor",
      "797 bind unknown entity: native message",
    );

    // The real bind: previous_component null proves the refusals
    // above bound nothing; the snapshot shows the binding on the
    // actor only.
    const bound = await logicClient.executeTool("logic.bind", {
      entity_id: "t797-actor",
      logical_path: "logic/a797",
      expected_scene_id: "t797-scene",
      expected_revision: "t797-scene@0",
      include_snapshot: true,
    });
    eq(bound.ok, true, "797 bind actor: ok");
    eq(bound.previous_component, null, "797 bind actor: nothing bound before");
    eq(
      (
        (bound.component as Record<string, unknown>).values as Record<
          string,
          unknown
        >
      ).asset_id,
      "lga_a797",
      "797 bind actor: component names the graph",
    );
    eq(bound.revision, "t797-scene@1", "797 bind actor: scene revision moved");
    const boundEntities = (bound.scene_state as Record<string, unknown>)
      .entities as Record<string, unknown>[];
    const actorAfter = boundEntities.find(
      (entity) => entity.id === "t797-actor",
    ) as Record<string, unknown>;
    const bystanderAfter = boundEntities.find(
      (entity) => entity.id === "t797-bystander",
    ) as Record<string, unknown>;
    eq(
      (
        (actorAfter.components as Record<string, unknown>[])[0]
          .values as Record<string, unknown>
      ).asset_id,
      "lga_a797",
      "797 bind actor: snapshot binding on the actor",
    );
    eq(
      (bystanderAfter.components as unknown[]).length,
      0,
      "797 bind actor: bystander untouched",
    );

    // Rebinding the same graph+version is an honest no-op.
    const rebound = await logicClient.executeTool("logic.bind", {
      entity_id: "t797-actor",
      logical_path: "logic/a797",
      expected_scene_id: "t797-scene",
      expected_revision: "t797-scene@1",
    });
    eq(rebound.ok, false, "797 rebind same: refused as no-op");
    eq(
      (rebound.error as Record<string, unknown>).cause,
      "effect_no_op",
      "797 rebind same: typed effect_no_op",
    );

    // AC3 session change: focus B, then apply to A through the
    // lane; typed session_changed, B untouched.
    const openedB = await logicClient.executeTool("logic.open", {
      logical_path: "logic/b797",
    });
    eq(openedB.ok, true, "797 open B: ok");
    const wrongSessionApply = await logicClient.executeTool(
      "logic.apply_command",
      {
        logical_path: "logic/a797",
        command_json: addSensor,
      },
    );
    eq(wrongSessionApply.ok, false, "797 wrong-session apply: refused");
    eq(
      (wrongSessionApply.error as Record<string, unknown>).cause,
      "session_changed",
      "797 wrong-session apply: typed session_changed",
    );
    eq(
      (wrongSessionApply.error as Record<string, unknown>).actual_logical_path,
      "logic/b797",
      "797 wrong-session apply: actual graph carried",
    );
    const reopenedB = await logicClient.executeTool("logic.open", {
      logical_path: "logic/b797",
    });
    eq(
      reopenedB.revision,
      "lga_b797@0",
      "797 wrong-session apply: B revision unchanged",
    );

    // Missing export and malformed bridge replies are never ok.
    const noLogicClient = new FakeModelContext();
    const noLogicAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({} as WindowWithBridge),
      modelContext: noLogicClient,
    });
    noLogicAdapter.register();
    const missingExport = await noLogicClient.executeTool(
      "logic.apply_command",
      { logical_path: "logic/a797", command_json: addSensor },
    );
    eq(missingExport.ok, false, "797 missing export apply: refused");
    eq(
      (missingExport.error as Record<string, unknown>).cause,
      "export_not_available",
      "797 missing export apply: typed export_not_available",
    );
    noLogicAdapter.dispose();

    const malformedLogicClient = new FakeModelContext();
    const malformedLogicAdapter = createWebMcpAdapter({
      gateway: createEditorGateway({
        ...logicBridge,
        logic_studio_apply_command: () => "not json",
      }),
      modelContext: malformedLogicClient,
    });
    malformedLogicAdapter.register();
    const malformedLogic = await malformedLogicClient.executeTool(
      "logic.apply_command",
      { logical_path: "logic/a797", command_json: addSensor },
    );
    eq(malformedLogic.ok, false, "797 malformed apply: never ok");
    eq(
      (malformedLogic.error as Record<string, unknown>).cause,
      "malformed_logic_result",
      "797 malformed apply: typed malformed_logic_result",
    );
    malformedLogicAdapter.dispose();

    logicAdapter.dispose();
  }

  console.log(`WEBMCP NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(
    "WEBMCP NODE PROOF: FAIL",
    error instanceof Error ? error.message : String(error),
  );
  throw error;
});
