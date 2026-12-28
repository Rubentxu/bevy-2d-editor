/**
 * Importers service — typed bindings for the importer WASM exports (ADR-0041).
 *
 * Provides a clean API surface for the ImportDialog and other UI components
 * that need to work with external source importers (Aseprite, LDtk, Tiled).
 *
 * ## WASM exports bound here
 *
 * 1. `register_importer_wasm(json)` — registers an importer from a JSON manifest
 * 2. `list_importers_wasm(kind?)` — lists all or filtered importers
 * 3. `import_external_source_wasm(kind, source_uri, bytes_b64, target)` — imports a file
 * 4. `reimport_external_source_wasm(source_uri)` — reimports an already-imported file
 * 5. `get_external_source_wasm(resource_ref)` — gets the provenance record
 */

import { waitForEditorReady } from "../editor-ready/wait";
import { parseTypedWasmError } from "./typed-wasm-error";
import { getEditorGateway } from "./EditorGateway";

/** Window augmented with the WASM bridge. */
interface WindowWithBridge {
  __bridge?: Record<string, unknown>;
  __bevyEngineStarted?: boolean;
  // §8 External Source Importers WASM exports (ADR-0041 / v0.93)
  list_importers_wasm?: (kind?: string) => Promise<string>;
  register_importer_wasm?: (json: string) => Promise<string>;
  import_external_source_wasm?: (
    kind: string,
    source_uri: string,
    bytes_b64: string,
    target_resource_ref: string,
  ) => Promise<string>;
  reimport_external_source_wasm?: (source_uri?: string) => Promise<string>;
  get_external_source_wasm?: (resource_ref: string) => Promise<string>;
  // OPFS staging bridges (engine-bridge): reimport reads the source bytes
  // back from the project store, so the selected file must be staged at its
  // source URI (and the in-memory mirror rehydrated) before reimporting.
  // The rehydrate export is currently exposed only on the dev/test
  // namespace (`__editorTest__.rehydrateProjectStore`); see stageSourceFile.
  opfs_save_file?: (
    path: string,
    content: string,
  ) => Promise<{ ok: boolean; error?: string }>;
  __editorTest__?: { rehydrateProjectStore?: () => Promise<unknown> | unknown };
}

/**
 * Read the WASM bridge. TASK-329/TASK-723: importer bindings live
 * behind the EditorGateway bridge registry; only the Rust-contract
 * `opfs_save_file`, the readiness flag and the DEV `__editorTest__`
 * namespace are still read from `window`.
 */
function readBridge(): WindowWithBridge | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as WindowWithBridge;
  return {
    ...(getEditorGateway().bridge as unknown as WindowWithBridge),
    __bevyEngineStarted: w.__bevyEngineStarted,
    opfs_save_file: w.opfs_save_file,
    __editorTest__: w.__editorTest__,
  };
}

/** Result wrapper for importer operations. */
export type ImporterResult<T> =
  { ok: true; value: T } | { ok: false; error: string; code?: string };

/** Descriptor for a registered importer. */
export interface ImporterDescriptor {
  id: string;
  kind: string;
  supported_versions: {
    min: { major: number; minor: number; patch: number };
    max: { major: number; minor: number; patch: number };
  };
  display_name: string;
}

/** Result of an import operation. */
export interface ImportResult {
  change_set_id: string;
  sidecar_path: string;
  parse_output: unknown;
  /** Real importer id that produced the operations (e.g. "builtin.ldtk"). */
  importer_id?: string;
  /** Number of operations queued in the pending ChangeSet (always > 0 on success). */
  op_count?: number;
  /** Number of resource drafts produced by the importer parse. */
  resource_draft_count?: number;
}

/**
 * Result of a reimport operation.
 *
 * TASK-49 contract: a changed source is only ever `queued` (real ops in the
 * ChangeWorkbench, new sidecar stashed until approval commits it) or
 * `no-op` (fingerprint unchanged). There is no applied status — nothing is
 * applied or persisted by the reimport call itself. An importer with no
 * real implementation rejects with an `Unsupported:` error instead.
 */
export interface ReimportResult {
  status: "no-op" | "queued";
  source_uri: string;
  change_set_id?: string;
  /** Ops queued in the pending ChangeSet (present when status is "queued"). */
  op_count?: number;
  diff?: {
    added: number;
    removed: number;
    modified_source: number;
    modified_editor: number;
    ownership_conflicts: number;
  };
}

/** Provenance record from a sidecar `.meta.json` file. */
export interface ExternalSource {
  kind: string;
  source_uri: string;
  fingerprint: string;
  importer_id: string;
  importer_version: { major: number; minor: number; patch: number };
  last_import_time: number;
  mappings: unknown[];
  ownership_rules: unknown[];
  schema_version: number;
}

/** Call a WASM export that takes no arguments. */
async function callNoArg<T>(
  fn: (() => Promise<string>) | undefined,
): Promise<ImporterResult<T>> {
  if (!fn) return { ok: false, error: "wasm export not available" };
  try {
    const result = await fn();
    try {
      return { ok: true, value: JSON.parse(result) as T };
    } catch {
      return { ok: true, value: result as unknown as T };
    }
  } catch (e) {
    return importerFailure(e);
  }
}

/**
 * TASK-336: map a thrown WASM value onto the failure variant.
 * Typed importer throws are the shared `{code, message}` JSON
 * string (e.g. `code: "unsupported"`); legacy plain strings keep
 * the raw text with no `code`. TASK-623: bridge-local parser
 * (`typed-wasm-error.ts`) — no SDK import.
 */
function importerFailure(e: unknown): {
  ok: false;
  error: string;
  code?: string;
} {
  const raw = e instanceof Error ? e.message : String(e);
  const typed = parseTypedWasmError(raw);
  return typed.code
    ? { ok: false, error: typed.message, code: typed.code }
    : { ok: false, error: typed.message };
}

/** Call a WASM export that takes one optional argument. */
async function callOneArg<T>(
  fn: ((arg: string | undefined) => Promise<string>) | undefined,
  arg: string | undefined,
): Promise<ImporterResult<T>> {
  if (!fn) return { ok: false, error: "wasm export not available" };
  try {
    const result = await fn(arg ?? undefined);
    try {
      return { ok: true, value: JSON.parse(result) as T };
    } catch {
      return { ok: true, value: result as unknown as T };
    }
  } catch (e) {
    return importerFailure(e);
  }
}

/** Call a WASM export that takes multiple string arguments. */
async function callMulti<T>(
  fn: ((...args: string[]) => Promise<string>) | undefined,
  ...args: string[]
): Promise<ImporterResult<T>> {
  if (!fn) return { ok: false, error: "wasm export not available" };
  try {
    const result = await fn(...args);
    try {
      return { ok: true, value: JSON.parse(result) as T };
    } catch {
      return { ok: true, value: result as unknown as T };
    }
  } catch (e) {
    return importerFailure(e);
  }
}

/**
 * List all registered importers, optionally filtered by kind.
 *
 * @param kind - Optional filter: "Aseprite", "Ldtk", "Tiled", or "Custom"
 */
export async function listImporters(
  kind?: string,
): Promise<ImporterResult<ImporterDescriptor[]>> {
  await waitForEditorReady();
  const w = readBridge();
  return callOneArg(w?.list_importers_wasm, kind);
}

/**
 * Register a new importer from a JSON manifest.
 *
 * @param manifest - JSON object with id, kind, supported_versions, display_name
 */
export async function registerImporter(
  manifest: Record<string, unknown>,
): Promise<ImporterResult<{ ok: boolean }>> {
  await waitForEditorReady();
  const w = readBridge();
  if (!w?.register_importer_wasm) {
    return { ok: false, error: "register_importer_wasm export not available" };
  }
  try {
    const result = await w.register_importer_wasm(JSON.stringify(manifest));
    try {
      return { ok: true, value: JSON.parse(result) as { ok: boolean } };
    } catch {
      return { ok: true, value: { ok: true } as { ok: boolean } };
    }
  } catch (e) {
    return importerFailure(e);
  }
}

/**
 * Import an external source file (Aseprite, LDtk, Tiled).
 *
 * @param kind - Source kind: "Aseprite", "Ldtk", or "Tiled"
 * @param sourceUri - Path/URI of the source file
 * @param bytesB64 - Base64-encoded file bytes
 * @param target - Destination resource path in the project
 */
export async function importExternalSource(
  kind: string,
  sourceUri: string,
  bytesB64: string,
  target: string,
): Promise<ImporterResult<ImportResult>> {
  await waitForEditorReady();
  const w = readBridge();
  return callMulti(
    w?.import_external_source_wasm,
    kind,
    sourceUri,
    bytesB64,
    target,
  );
}

/**
 * Stage source file bytes in the project store at `sourceUri`.
 *
 * The WASM reimport route reads the (possibly changed) source back from
 * the store by URI, so callers must stage the newly selected file here —
 * and rehydrate the in-memory mirror — before calling
 * {@link reimportExternalSource}. Importer sources (LDtk/Tiled/Aseprite
 * JSON) are text, so the file content is staged as-is.
 */
export async function stageSourceFile(
  sourceUri: string,
  content: string,
  options?: { requireMirrorSync?: boolean },
): Promise<ImporterResult<boolean>> {
  await waitForEditorReady();
  const w = readBridge();
  if (!w?.opfs_save_file) {
    return { ok: false, error: "opfs_save_file bridge not available" };
  }
  try {
    const saved = await w.opfs_save_file(sourceUri, content);
    if (!saved.ok) {
      return {
        ok: false,
        error: saved.error ?? `failed to stage source file '${sourceUri}'`,
      };
    }
    // Raw OPFS writes bypass the engine's in-memory mirror, which is what
    // the WASM store reads. Sync it via the rehydrate export when exposed.
    // It currently lives only on the dev/test namespace; a production
    // binding is a declared follow-up (the Rust export already exists).
    const rehydrate = w.__editorTest__?.rehydrateProjectStore;
    if (typeof rehydrate === "function") {
      await rehydrate();
    } else if (options?.requireMirrorSync) {
      // Fail closed: proceeding would reimport stale bytes and could
      // report a false no-op. Surface the gap instead of hiding it.
      return {
        ok: false,
        error:
          "Cannot stage source for reimport: project-store mirror sync " +
          "(rehydrate_project_store) is not exposed as a product bridge",
      };
    }
    return { ok: true, value: true };
  } catch (e) {
    return importerFailure(e);
  }
}

/**
 * Re-import an already-imported external source file.
 *
 * The recorded importer re-parses the bytes staged at `sourceUri` and
 * queues the real ops for human review in the Change Workbench
 * (`status: "queued"`, with `op_count`); approval there is the only way
 * the change is applied and the new sidecar persisted. An unchanged
 * fingerprint returns `status: "no-op"`. Stage the new bytes first with
 * {@link stageSourceFile}.
 *
 * @param sourceUri - Path/URI of the source file
 */
export async function reimportExternalSource(
  sourceUri: string,
): Promise<ImporterResult<ReimportResult>> {
  await waitForEditorReady();
  const w = readBridge();
  return callOneArg(w?.reimport_external_source_wasm, sourceUri);
}

/**
 * Get the provenance record for an imported resource.
 *
 * Reads the sidecar `.meta.json` file associated with the resource.
 *
 * @param resourceRef - The logical path of the imported resource
 * @returns The ExternalSource record, or null if no sidecar exists
 */
export async function getExternalSource(
  resourceRef: string,
): Promise<ImporterResult<ExternalSource | null>> {
  await waitForEditorReady();
  const w = readBridge();
  if (!w?.get_external_source_wasm) {
    return {
      ok: false,
      error: "get_external_source_wasm export not available",
    };
  }
  try {
    const result = await w.get_external_source_wasm(resourceRef);
    if (result === "null") {
      return { ok: true, value: null };
    }
    try {
      return { ok: true, value: JSON.parse(result) as ExternalSource };
    } catch {
      return { ok: true, value: result as unknown as ExternalSource };
    }
  } catch (e) {
    return importerFailure(e);
  }
}

/** Supported external source kinds. */
export type SourceKind = "Aseprite" | "Ldtk" | "Tiled";

/** Human-readable labels for source kinds. */
export const SOURCE_KIND_LABELS: Record<SourceKind, string> = {
  Aseprite: "Aseprite (.json + .png)",
  Ldtk: "LDtk (.ldtk)",
  Tiled: "Tiled (.json)",
};

/** File extension filters for each source kind. */
export const SOURCE_KIND_EXTENSIONS: Record<SourceKind, string[]> = {
  Aseprite: [".json"],
  Ldtk: [".ldtk"],
  Tiled: [".json"],
};
