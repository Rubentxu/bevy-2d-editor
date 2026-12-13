/**
 * Thin wrappers around window.asset_files_* WASM bindings.
 * All functions wait for the engine to be ready before invoking.
 *
 * Asset files are binary textures stored in OPFS `resources/` directory.
 * Owned by WASM editor-core, not a frontend-only service.
 *
 * Uses the canonical `OpfsResult<T>` envelope from `types/opfs.ts`.
 */

import type { OpfsResult } from "../types/opfs";
import { callBridge, bridgeReady } from "./bridge-call";
import { emit, inFlightSaveCounter } from "./hot-reload";

export type AssetFileKind = "Texture" | "Audio" | "Font";

export interface AssetFile {
  id: string;
  path: string;
  name: string;
  kind: AssetFileKind;
  mime_type: string;
  size_bytes: number;
}

/** Texture profile kinds (TASK-63). The profile changes only the effective
 *  sampling filter; pixels are never transformed in this increment. */
export type TextureProfileKind = "pixel_art" | "illustration";

/** Profile metadata recorded in the asset sidecar (`<id>.meta.json`). */
export interface TextureProfileMetadata {
  source: string;
  fingerprint: string;
  profile: TextureProfileKind;
  profile_version: number;
  derived?: string;
}

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

/**
 * Validate that image bytes actually decode before they are registered
 * (TASK-85). The WASM bridge only checks the declared MIME string and
 * stores the bytes verbatim, so a corrupt/non-image file named `.png`
 * previously returned `ok: true`, left a phantom asset in `resources/`,
 * and surfaced later as a magenta sprite far from the import. Decoding
 * here — before any bridge call — means a failed import writes nothing:
 * no phantom asset, and a previous valid asset under the same name is
 * not overwritten either. Non-image MIME types keep the bridge's own
 * rejection path untouched.
 */
async function validateImageBytes(
  name: string,
  mimeType: string,
  bytes: Uint8Array,
): Promise<void> {
  if (!mimeType.toLowerCase().startsWith("image/")) return;
  if (bytes.length === 0) {
    throw new Error(
      `Invalid image "${name}": file is empty (declared "${mimeType}"). The asset was not imported.`,
    );
  }
  let objectUrl: string | null = null;
  try {
    const blob = new Blob([new Uint8Array(bytes)], { type: mimeType });
    objectUrl = URL.createObjectURL(blob);
    const img = new Image();
    img.src = objectUrl;
    if (typeof img.decode === "function") {
      await img.decode();
    } else {
      await new Promise<void>((resolve, reject) => {
        img.onload = () => resolve();
        img.onerror = () =>
          reject(new Error("image failed to load while decoding"));
      });
    }
    if (!img.naturalWidth || !img.naturalHeight) {
      throw new Error("decoded image has no dimensions");
    }
  } catch (err) {
    const cause = err instanceof Error ? err.message : String(err);
    throw new Error(
      `Invalid image "${name}": could not decode the file bytes as "${mimeType}" (${cause}). The asset was not imported.`,
    );
  } finally {
    if (objectUrl) URL.revokeObjectURL(objectUrl);
  }
}

function parseOpfs<T>(raw: unknown): OpfsResult<T> {
  if (typeof raw === "string") {
    return JSON.parse(raw) as OpfsResult<T>;
  }
  return raw as OpfsResult<T>;
}

/**
 * List all asset files in the `resources/` directory.
 * @returns Array of AssetFile metadata.
 * @throws Error if the WASM engine is unavailable or the operation fails.
 */
export async function listAssetFiles(): Promise<AssetFile[]> {
  await waitForEngine();
  const parsed = parseOpfs<AssetFile[]>(await callBridge("list_asset_files"));
  if (!parsed.ok) throw new Error(parsed.error);
  return parsed.value!;
}

/**
 * Import a binary asset file into OPFS.
 * Creates the binary file and its metadata sidecar.
 * @param name - File name (e.g. "player.png")
 * @param mimeType - MIME type (e.g. "image/png")
 * @param bytes - Raw file bytes
 * @returns Created AssetFile on success.
 */
export async function importAssetFile(
  name: string,
  mimeType: string,
  bytes: Uint8Array,
): Promise<AssetFile> {
  // TASK-85: decode-validate image bytes before registering anything.
  await validateImageBytes(name, mimeType, bytes);
  await waitForEngine();
  inFlightSaveCounter.incr();
  try {
    const jsBytes = new Uint8Array(bytes);
    const parsed = parseOpfs<AssetFile>(
      await callBridge("import_asset_file", name, mimeType, jsBytes),
    );
    if (!parsed.ok) throw new Error(parsed.error);
    emit({ type: "hot-reload-asset", assetId: name });
    return parsed.value!;
  } finally {
    inFlightSaveCounter.decr();
  }
}

/**
 * Read the raw bytes of an asset file by id.
 * @param id - The asset file id (which equals its path, e.g. "player.png")
 * @returns Uint8Array bytes on success.
 */
export async function readAssetFileBytes(id: string): Promise<Uint8Array> {
  await waitForEngine();
  const parsed = parseOpfs<{ kind: "ok"; value: number[] }>(
    await callBridge("read_asset_file_bytes", id),
  );
  if (!parsed.ok) throw new Error(parsed.error);
  // value is a JSON-serialized array of bytes from serde_json
  const arr = parsed.value as unknown as number[];
  return new Uint8Array(arr);
}

/**
 * Read the texture profile recorded for an asset (TASK-63).
 * @param id - The asset file id (equals its path, e.g. "player.png").
 * @returns The profile metadata, or null when the asset has none.
 */
export async function getTextureProfile(
  id: string,
): Promise<TextureProfileMetadata | null> {
  await waitForEngine();
  const parsed = parseOpfs<TextureProfileMetadata | null>(
    await callBridge("get_texture_profile", id),
  );
  if (!parsed.ok) throw new Error(parsed.error);
  return parsed.value ?? null;
}

/**
 * Apply, replace, or clear the texture profile of an asset (TASK-63).
 * Records the source fingerprint of the current bytes in the existing
 * sidecar; the scene keeps referencing the original asset and only the
 * effective sampler changes in preview. Emits a hot-reload so the preview
 * re-resolves the sprite with the new sampler.
 * @param id - The asset file id.
 * @param profile - "pixel_art", "illustration", or null to clear.
 * @param derived - Optional derived asset id reference (empty = none).
 * @returns The recorded metadata, or null when cleared.
 */
export async function setTextureProfile(
  id: string,
  profile: TextureProfileKind | null,
  derived = "",
): Promise<TextureProfileMetadata | null> {
  await waitForEngine();
  inFlightSaveCounter.incr();
  try {
    const parsed = parseOpfs<TextureProfileMetadata | null>(
      await callBridge("set_texture_profile", id, profile ?? "", derived),
    );
    if (!parsed.ok) throw new Error(parsed.error);
    emit({ type: "hot-reload-asset", assetId: id });
    return parsed.value ?? null;
  } finally {
    inFlightSaveCounter.decr();
  }
}

/**
 * Delete an asset file and its metadata sidecar from OPFS.
 * @param id - The asset file id.
 */
export async function deleteAssetFile(id: string): Promise<void> {
  await waitForEngine();
  inFlightSaveCounter.incr();
  try {
    const parsed = parseOpfs<null>(await callBridge("delete_asset_file", id));
    if (!parsed.ok) throw new Error(parsed.error);
    emit({ type: "hot-reload-asset", assetId: id });
  } finally {
    inFlightSaveCounter.decr();
  }
}
