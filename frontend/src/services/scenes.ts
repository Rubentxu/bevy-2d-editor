/**
 * Thin wrappers around scene WASM bindings — routed through the typed
 * EditorGateway (Wave D1). Public signatures unchanged.
 */

import { getEditorGateway } from "./EditorGateway";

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
 * saved baseline in the backend session, then switch. Falls back to
 * a plain commit only when the WASM build lacks the binding.
 */
export async function sceneDiscardAndSwitch(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (b?.scene_discard_and_switch) {
    await b.scene_discard_and_switch(id);
    return;
  }
  await sceneSwitchCommit(id);
}

/**
 * TASK-458: Discard-in-place — revert a scene to its saved baseline
 * without switching away (the single-scene case: there is no target
 * to switch to, and LAST_SCENE forbids deleting it). Backed by the
 * `discard_scene_changes` WASM binding (TASK-138); throws when the
 * binding is unavailable so the caller can surface the failure.
 */
export async function sceneDiscardChanges(id: string): Promise<void> {
  await waitForEngine();
  const b = bridge();
  if (!b?.discard_scene_changes)
    throw new Error("discard_scene_changes export not available");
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
