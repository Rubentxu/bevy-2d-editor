/**
 * AssetApi — intent-level Scene Asset operations (TASK-18).
 *
 * This module is the typed seam between React components and the Rust
 * `scene_asset_*` WASM bindings for ONE flow: catalog list → open →
 * save (the save/reopen roundtrip). Components express intent
 * (`assetApi.open(assetId)`, `assetApi.save()`) and never see bridge
 * names or raw JSON strings.
 *
 * Why a new file instead of extending `scene-assets.ts`: following the
 * TASK-16 `scene-api.ts` precedent, the intent surface lives apart
 * from the 800-line legacy service, which keeps its existing exported
 * signatures as a façade delegating to this backend. The rest of
 * `scene-assets.ts` (instances, overrides, previews) is untouched.
 *
 * Flow characterization (why open+save): real callers exist in
 * `useSceneAssets` (`open`/`save` callbacks) and the roundtrip crosses
 * the WASM boundary for real — `open_scene_asset` loads the body from
 * OPFS into the editor session and `save_scene_asset` writes it back
 * body-first with a catalog version bump (editor-bevy `lib.rs`).
 * `list` is included because it feeds `open` in the same callers and
 * shares the same JSON-parse seam.
 *
 * Error route (AC2), characterized from the Rust bindings — every
 * failure is thrown as an untyped JS *string* (`JsValue::from_str`),
 * never a typed object like `scene_rename` (TASK-15):
 * - missing asset: `"Asset not found: {asset_id}"` (open + save step 2)
 *   → `AssetNotFoundError` (`code: "NOT_FOUND"`, `assetId` extracted).
 * - save with nothing open: `"No asset open"` → `AssetNotOpenError`.
 * - corrupt stored body: Rust-side `"Parse error: {serde}"` (open)
 *   → `AssetInvalidJsonError`; likewise a malformed string crossing
 *   the bridge is caught here and rethrown as `AssetInvalidJsonError`
 *   instead of leaking a raw `SyntaxError`.
 * - anything else (OPFS I/O strings, the plain `Error` from
 *   `callBridge` when a binding is missing) propagates unchanged —
 *   readable, but unclassified. No Rust change is made.
 *
 * This module has no runtime imports so the adapter can be unit-tested
 * outside the browser with a recording fake bridge (TASK-18 fake
 * spec). Type-only imports from `scene-assets` are erased at runtime.
 */

import type {
  SceneAssetCatalogEntry,
  SceneAssetDocument,
} from "./scene-assets";

/** Bridge seam: the `callBridge` subset this flow needs. */
export type AssetBridgeCall = (
  name: string,
  ...args: unknown[]
) => Promise<unknown>;

export interface AssetApiDeps {
  call: AssetBridgeCall;
  /** Resolves when the WASM engine is ready (mirrors `bridgeReady`). */
  ready: () => Promise<void>;
}

/**
 * Typed failure for a missing Scene Asset (TASK-15 `SceneRenameError`
 * style): branch on `error.code === "NOT_FOUND"` / `error.assetId`
 * instead of matching the Rust string.
 */
export class AssetNotFoundError extends Error {
  readonly code = "NOT_FOUND";
  readonly assetId: string;

  constructor(assetId: string, message: string) {
    super(message);
    this.name = "AssetNotFoundError";
    this.assetId = assetId;
  }
}

/** Typed failure for `save` with no Scene Asset currently open. */
export class AssetNotOpenError extends Error {
  readonly code = "NOT_OPEN";

  constructor(message: string) {
    super(message);
    this.name = "AssetNotOpenError";
  }
}

/**
 * Typed failure for malformed JSON — either a Rust-side body parse
 * failure (`"Parse error: …"`) or a malformed string returned across
 * the bridge. Never a raw `SyntaxError`.
 */
export class AssetInvalidJsonError extends Error {
  readonly code = "INVALID_JSON";

  constructor(message: string) {
    super(message);
    this.name = "AssetInvalidJsonError";
  }
}

const ASSET_NOT_FOUND_PREFIX = "Asset not found: ";
const ASSET_PARSE_ERROR_PREFIX = "Parse error: ";
const NO_ASSET_OPEN_MESSAGE = "No asset open";

/**
 * Map a raw bridge throw onto the typed taxonomy above. Unclassified
 * throws (OPFS strings, missing-binding `Error`) return unchanged.
 */
function classifyAssetError(error: unknown, assetId?: string): unknown {
  if (typeof error !== "string") return error;
  if (error.startsWith(ASSET_NOT_FOUND_PREFIX)) {
    const id = assetId ?? error.slice(ASSET_NOT_FOUND_PREFIX.length);
    return new AssetNotFoundError(id, error);
  }
  if (error === NO_ASSET_OPEN_MESSAGE) {
    return new AssetNotOpenError(error);
  }
  if (error.startsWith(ASSET_PARSE_ERROR_PREFIX)) {
    return new AssetInvalidJsonError(
      `Scene Asset document is not valid JSON: ${error.slice(ASSET_PARSE_ERROR_PREFIX.length)}`,
    );
  }
  return error;
}

/** Parse a bridge payload, mapping `SyntaxError` → `AssetInvalidJsonError`. */
function parseAssetJson<T>(raw: unknown, context: string): T {
  if (typeof raw !== "string") return raw as T;
  try {
    return JSON.parse(raw) as T;
  } catch (e) {
    const detail = e instanceof Error ? e.message : String(e);
    throw new AssetInvalidJsonError(
      `${context} returned invalid JSON: ${detail}`,
    );
  }
}

export interface AssetApi {
  /** List catalog entries, optionally filtered by role (`undefined` = all). */
  list(roleFilter?: string): Promise<SceneAssetCatalogEntry[]>;
  /**
   * Open a Scene Asset into the editor session and return its parsed
   * document. Rejects with `AssetNotFoundError` when the id is absent
   * and `AssetInvalidJsonError` when the stored body is corrupt.
   */
  open(assetId: string): Promise<SceneAssetDocument>;
  /**
   * Save the currently open Scene Asset. Resolves with the Rust
   * confirmation string (`"Saved {path} v{n}"`). Rejects with
   * `AssetNotOpenError` when nothing is open.
   */
  save(): Promise<string>;
}

export function createAssetApi(deps: AssetApiDeps): AssetApi {
  return {
    async list(roleFilter?: string) {
      await deps.ready();
      let result: unknown;
      try {
        result = await deps.call("list_scene_assets", roleFilter ?? null);
      } catch (e) {
        throw classifyAssetError(e);
      }
      return parseAssetJson<SceneAssetCatalogEntry[]>(
        result,
        "list_scene_assets",
      );
    },

    async open(assetId: string) {
      await deps.ready();
      let result: unknown;
      try {
        result = await deps.call("open_scene_asset", assetId);
      } catch (e) {
        throw classifyAssetError(e, assetId);
      }
      return parseAssetJson<SceneAssetDocument>(
        result,
        `open_scene_asset(${assetId})`,
      );
    },

    async save() {
      await deps.ready();
      try {
        const result = await deps.call("save_scene_asset");
        return typeof result === "string" ? result : String(result);
      } catch (e) {
        throw classifyAssetError(e);
      }
    },
  };
}
