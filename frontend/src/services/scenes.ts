/**
 * Thin wrappers around scene WASM bindings — routed through the typed
 * EditorGateway (Wave D1). Public signatures unchanged.
 */

import { DiscardExportUnavailableError } from "../engine-bridge";
import { getEditorGateway } from "./EditorGateway";

export { DiscardExportUnavailableError };

interface SceneInfo {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
}

interface SwitchResult {
  switched: boolean;
  dirtyPromptRequired: boolean;
  sourceName: string | null;
}

function bridge() {
  return getEditorGateway().bridge;
}

async function waitForEngine(): Promise<void> {
  await getEditorGateway().whenReady();
}

export async function sceneCreate(name: string): Promise<string> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_create) throw new Error("scene_create export not available");
  return b.scene_create(name);
}

/**
 * TASK-539: explicit-copy create — the new scene starts as a copy
 * of the currently open scene. Only ever called when the user
 * ticked the copy option in the create dialog; plain
 * `sceneCreate` above always starts empty.
 */
export async function sceneCreateCopy(name: string): Promise<string> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_create_copy)
    throw new Error("scene_create_copy export not available");
  return b.scene_create_copy(name);
}

export async function sceneSwitch(id: string): Promise<SwitchResult> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_switch) throw new Error("scene_switch export not available");
  const result = await b.scene_switch(id);
  return typeof result === "string" ? JSON.parse(result) : result;
}

export async function sceneSwitchCommit(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_switch_commit)
    throw new Error("scene_switch_commit export not available");
  await b.scene_switch_commit(id);
}

/**
 * TASK-138: Discard-and-switch — revert the current scene to its
 * saved baseline in the backend session, then switch.
 *
 * TASK-697 (R26 b06): when the WASM build lacks the discard
 * binding this throws the typed `DiscardExportUnavailableError`
 * BEFORE any mutation — it must never fall back to
 * `sceneSwitchCommit`, which persists the dirty focus (the exact
 * opposite of Discard). Callers (the unsaved-changes guard) catch
 * the error, surface it and keep the dialog and draft untouched.
 */
export async function sceneDiscardAndSwitch(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_discard_and_switch)
    throw new DiscardExportUnavailableError("scene_discard_and_switch");
  await b.scene_discard_and_switch(id);
}

/**
 * TASK-458: Discard-in-place — revert a scene to its saved baseline
 * without switching away (the single-scene case: there is no target
 * to switch to, and LAST_SCENE forbids deleting it). Backed by the
 * `discard_scene_changes` WASM binding (TASK-138).
 *
 * TASK-697 (R26 b06): throws the typed
 * `DiscardExportUnavailableError` when the binding is unavailable,
 * before any mutation, so the caller can surface the failure and
 * keep editing (no commit substitute, no lost draft).
 */
export async function sceneDiscardChanges(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (!b?.discard_scene_changes)
    throw new DiscardExportUnavailableError("discard_scene_changes");
  await b.discard_scene_changes(id);
}

export async function sceneDelete(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_delete) throw new Error("scene_delete export not available");
  await b.scene_delete(id);
}

/**
 * Typed error thrown by the Rust `scene_rename` binding (TASK-15 route b).
 *
 * The binding throws a plain JS object `{ code, message }` (see
 * `SceneRegistryError::to_js_object` in editor-bevy); this class is the
 * TS-side discriminant so callers can branch on `error.code` (e.g.
 * `"NOT_FOUND"` for a nonexistent scene id) instead of parsing a string.
 */
export class SceneRenameError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "SceneRenameError";
    this.code = code;
  }
}

function isSceneRegistryErrorObject(
  e: unknown,
): e is { code: string; message: string } {
  return (
    typeof e === "object" &&
    e !== null &&
    typeof (e as { code?: unknown }).code === "string" &&
    typeof (e as { message?: unknown }).message === "string"
  );
}

export async function sceneRename(
  id: string,
  newName: string,
): Promise<string> {
  await waitForEngine();
  const b = bridge();
  if (!b?.scene_rename) throw new Error("scene_rename export not available");
  try {
    return await b.scene_rename(id, newName);
  } catch (e) {
    if (isSceneRegistryErrorObject(e)) {
      throw new SceneRenameError(e.code, e.message);
    }
    throw e;
  }
}

/**
 * TASK-504 (R12-A): typed receipt returned by the Rust `save_scene`
 * write (`SaveSceneReceipt` in editor-bevy `lib.rs`, serialized over
 * the existing string return). `persistedRevision` is the focus
 * revision captured with the snapshot that was actually written;
 * `focusState` says how the focus related to that snapshot after the
 * deferred OPFS write landed (`current` = still that revision,
 * `advanced` = edited during the write, `otherScene` = user moved
 * to another scene, `none` = nothing focused).
 */
export interface SceneSaveReceipt {
  path: string;
  name: string;
  sceneId: string;
  persistedRevision: number;
  currentRevision: number;
  currentSceneId: string | null;
  focusState: "current" | "advanced" | "otherScene" | "none";
}

function isSceneSaveReceipt(value: unknown): value is SceneSaveReceipt {
  if (typeof value !== "object" || value === null) return false;
  const r = value as Record<string, unknown>;
  return (
    typeof r.path === "string" &&
    typeof r.name === "string" &&
    typeof r.sceneId === "string" &&
    r.sceneId.length > 0 &&
    typeof r.persistedRevision === "number" &&
    Number.isFinite(r.persistedRevision) &&
    typeof r.currentRevision === "number" &&
    Number.isFinite(r.currentRevision) &&
    (r.currentSceneId === null || typeof r.currentSceneId === "string") &&
    (r.focusState === "current" ||
      r.focusState === "advanced" ||
      r.focusState === "otherScene" ||
      r.focusState === "none")
  );
}

/**
 * TASK-504 (R12-A): save the focused scene under `name` and resolve
 * with the PERSISTED receipt from the write itself. Throws with
 * cause when the bridge is unavailable or returns anything that is
 * not a well-formed receipt — callers must never confirm a save from
 * a bare success signal or a re-read.
 */
export async function sceneSave(name: string): Promise<SceneSaveReceipt> {
  await waitForEngine();
  const b = bridge();
  if (!b?.save_scene) throw new Error("save_scene export not available");
  const result = await b.save_scene(name);
  const receipt: unknown =
    typeof result === "string" ? JSON.parse(result) : result;
  if (!isSceneSaveReceipt(receipt)) {
    throw new Error(
      `save_scene returned an unusable receipt for scene "${name}"`,
    );
  }
  return receipt;
}

export async function listScenesExtended(): Promise<SceneInfo[]> {
  await waitForEngine();
  const b = bridge();
  if (!b?.list_scenes_extended)
    throw new Error("list_scenes_extended export not available");
  const result = await b.list_scenes_extended();
  return typeof result === "string" ? JSON.parse(result) : result;
}

export async function getCurrentSceneId(): Promise<string | null> {
  await waitForEngine();
  const b = bridge();
  if (!b?.get_current_scene_id)
    throw new Error("get_current_scene_id export not available");
  return (await b.get_current_scene_id()) ?? null;
}
