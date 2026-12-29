/**
 * TASK-523 (DIST-04): portable project backup on the real OPFS files.
 *
 * Format — the TASK-40 spike decision (ADOPT), implemented on the
 * production frontier instead of a second format: a deterministic ZIP
 * whose entries are exactly the project files as stored in OPFS
 * (`project.json`, `scenes/*.scene.json`, `assets/**`, `resources/**`,
 * `sources/**`, …), sorted by path with a fixed DOS date, plus one
 * additive manifest entry (`backup-manifest.json`) declaring format,
 * version, per-file SHA-256/size, an included code draft and any
 * excluded data. The TASK-40 Python UAT proved this shape
 * byte-transparent (hashes identical through zip + Git + reimport);
 * what was missing was the production service, the validation gate
 * and the dirty-destination resolution.
 *
 * The writer uses ZIP STORE (no compression): deterministic by
 * construction and dependency-free. The reader accepts STORE and
 * DEFLATE (via the platform `DecompressionStream`) and verifies
 * CRC-32 + size per entry before anything is written anywhere.
 *
 * Nothing here touches the engine mirror: export reads the OPFS
 * bridges (`opfs_list_tree` / `opfs_load_binary`) directly, and
 * restore writes through `opfs_save_binary` / `opfs_delete_file`;
 * the caller rehydrates (`rehydrate_project_store`) and reloads
 * (`load_project`) afterwards, exactly like `mountSample`.
 *
 * @see docs/spikes/task40-filesystem-git.md (ADOPT zip sobre ProjectStore)
 */

export const BACKUP_FORMAT = "bevy2d-project-backup";
export const BACKUP_FORMAT_VERSION = 1;
export const BACKUP_MANIFEST_PATH = "backup-manifest.json";
export const BACKUP_DOWNLOAD_NAME = "bevy2d-project-backup.zip";

/**
 * Editor UI state that shares the OPFS namespace but is not project
 * data (`useDockPrefs` writes dock layout + workspace presets
 * here). Backups neither carry it nor delete it on restore: a
 * restored project must not reset the destination editor's layout,
 * and a destination holding only this file is still empty.
 */
export const EDITOR_UI_OPFS_PATH = "dock-prefs.json";

export function isEditorUiOpfsFile(path: string): boolean {
  return path === EDITOR_UI_OPFS_PATH;
}

export interface BackupFileEntry {
  readonly path: string;
  readonly bytes: number;
  readonly sha256: string;
}

export interface BackupExcluded {
  readonly path?: string;
  readonly reason: string;
}

export interface BackupManifest {
  readonly format: string;
  readonly version: number;
  readonly files: readonly BackupFileEntry[];
  /** Active code draft folded into `sources/…` when present. */
  readonly codeDraft: { readonly path: string } | null;
  readonly excluded: readonly BackupExcluded[];
}

export interface ValidatedBackup {
  readonly manifest: BackupManifest;
  /** Project files only (manifest excluded), path → exact bytes. */
  readonly files: ReadonlyMap<string, Uint8Array>;
}

export class BackupError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "BackupError";
  }
}

/** The active code draft the composition root hands to export. */
export interface CodeDraftForBackup {
  /** OPFS path the draft belongs to, e.g. `sources/main.rs`. */
  readonly opfsPath: string;
  readonly content: string;
  readonly dirty: boolean;
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

// ── CRC-32 (IEEE, table-driven) ─────────────────────────────────────

const CRC_TABLE: Uint32Array = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

export function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i += 1) {
    crc = (CRC_TABLE[(crc ^ bytes[i]) & 0xff] ^ (crc >>> 8)) >>> 0;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

// ── Path guard (zip-slip + OPFS confinement) ────────────────────────

/**
 * A backup entry path must stay inside the project root: relative,
 * `/`-separated, no empty/dot/dot-dot segments, no backslash, no
 * absolute or drive prefix, no trailing slash (files only). Mirrors
 * the TASK-40 UAT guard probe (8/8 cases).
 */
export function assertSafeBackupPath(path: string): void {
  if (typeof path !== "string" || path.length === 0) {
    throw new BackupError("Backup entry has an empty path");
  }
  if (path.includes("\\")) {
    throw new BackupError(`Backup entry path uses a backslash: "${path}"`);
  }
  if (path.startsWith("/") || /^[A-Za-z]:/.test(path) || path.includes("\0")) {
    throw new BackupError(`Backup entry path is not relative: "${path}"`);
  }
  if (path.endsWith("/")) {
    throw new BackupError(`Backup entry path is a directory: "${path}"`);
  }
  for (const segment of path.split("/")) {
    if (segment === "" || segment === "." || segment === "..") {
      throw new BackupError(
        `Backup entry path escapes the project root: "${path}"`,
      );
    }
  }
}

function sortedPaths(paths: Iterable<string>): string[] {
  return [...paths].sort();
}

// ── Deterministic ZIP writer (STORE) ────────────────────────────────

// Fixed DOS date 1980-01-01 (TASK-40 determinism: two builds of the
// same snapshot are byte-identical).
const DOS_TIME = 0;
const DOS_DATE = (1 << 5) | 1; // month=1, day=1, year=1980
const ZIP_VERSION = 20;
const ZIP_FLAG_UTF8 = 0x0800;
const ZIP_METHOD_STORE = 0;

interface ZipEntryBytes {
  readonly path: string;
  readonly data: Uint8Array;
}

/** Build a deterministic STORE zip from already-sorted entries. */
export function buildDeterministicZip(
  entries: readonly ZipEntryBytes[],
): Uint8Array {
  const chunks: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  const push = (chunk: Uint8Array): void => {
    chunks.push(chunk);
    offset += chunk.length;
  };
  for (const entry of entries) {
    assertSafeBackupPath(entry.path);
    const name = textEncoder.encode(entry.path);
    const crc = crc32(entry.data);
    const size = entry.data.length;
    if (size > 0xffffffff) {
      throw new BackupError(`Backup entry too large: "${entry.path}"`);
    }
    const localOffset = offset;
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, ZIP_VERSION, true);
    local.setUint16(6, ZIP_FLAG_UTF8, true);
    local.setUint16(8, ZIP_METHOD_STORE, true);
    local.setUint16(10, DOS_TIME, true);
    local.setUint16(12, DOS_DATE, true);
    local.setUint32(14, crc, true);
    local.setUint32(18, size, true);
    local.setUint32(22, size, true);
    local.setUint16(26, name.length, true);
    local.setUint16(28, 0, true);
    push(new Uint8Array(local.buffer));
    push(name);
    push(entry.data);

    const cen = new DataView(new ArrayBuffer(46));
    cen.setUint32(0, 0x02014b50, true);
    cen.setUint16(4, ZIP_VERSION, true);
    cen.setUint16(6, ZIP_VERSION, true);
    cen.setUint16(8, ZIP_FLAG_UTF8, true);
    cen.setUint16(10, ZIP_METHOD_STORE, true);
    cen.setUint16(12, DOS_TIME, true);
    cen.setUint16(14, DOS_DATE, true);
    cen.setUint32(16, crc, true);
    cen.setUint32(20, size, true);
    cen.setUint32(24, size, true);
    cen.setUint16(28, name.length, true);
    cen.setUint32(42, localOffset, true);
    central.push(new Uint8Array(cen.buffer), name);
  }
  const centralStart = offset;
  let centralSize = 0;
  for (const chunk of central) {
    push(chunk);
    centralSize += chunk.length;
  }
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, entries.length, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(12, centralSize, true);
  end.setUint32(16, centralStart, true);
  push(new Uint8Array(end.buffer));

  const out = new Uint8Array(offset);
  let pos = 0;
  for (const chunk of chunks) {
    out.set(chunk, pos);
    pos += chunk.length;
  }
  return out;
}

// ── ZIP reader (STORE + DEFLATE, CRC-verified) ──────────────────────

const ZIP_METHOD_DEFLATE = 8;

async function inflateRaw(data: Uint8Array): Promise<Uint8Array> {
  const StreamCtor = (
    globalThis as { DecompressionStream?: typeof DecompressionStream }
  ).DecompressionStream;
  if (!StreamCtor) {
    throw new BackupError(
      "This browser cannot decompress DEFLATE backup entries (DecompressionStream unavailable)",
    );
  }
  const stream = new Blob([data as BlobPart])
    .stream()
    .pipeThrough(new StreamCtor("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/**
 * Parse a backup zip into path → bytes. Verifies the central
 * directory, per-entry CRC-32 and uncompressed size. Duplicate
 * paths are rejected here; case-insensitive collisions and the
 * manifest cross-check live in `validateBackup`.
 */
export async function readBackupZip(
  bytes: Uint8Array,
): Promise<Map<string, Uint8Array>> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // EOCD lives in the last min(64KiB + 22) bytes.
  const scanStart = Math.max(0, bytes.length - (0x10000 + 22));
  let eocd = -1;
  for (let i = bytes.length - 22; i >= scanStart; i -= 1) {
    if (view.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) {
    throw new BackupError(
      "Not a ZIP backup (end-of-central-directory not found)",
    );
  }
  const entryCount = view.getUint16(eocd + 10, true);
  let cursor = view.getUint32(eocd + 16, true);
  const files = new Map<string, Uint8Array>();
  for (let n = 0; n < entryCount; n += 1) {
    if (
      cursor + 46 > bytes.length ||
      view.getUint32(cursor, true) !== 0x02014b50
    ) {
      throw new BackupError("Corrupt ZIP backup (bad central directory)");
    }
    const method = view.getUint16(cursor + 10, true);
    const expectedCrc = view.getUint32(cursor + 16, true);
    const compressedSize = view.getUint32(cursor + 20, true);
    const uncompressedSize = view.getUint32(cursor + 24, true);
    const nameLen = view.getUint16(cursor + 28, true);
    const extraLen = view.getUint16(cursor + 30, true);
    const commentLen = view.getUint16(cursor + 32, true);
    const localOffset = view.getUint32(cursor + 42, true);
    if (
      compressedSize === 0xffffffff ||
      uncompressedSize === 0xffffffff ||
      localOffset === 0xffffffff
    ) {
      throw new BackupError("ZIP64 backups are not supported");
    }
    const name = textDecoder.decode(
      bytes.subarray(cursor + 46, cursor + 46 + nameLen),
    );
    if (files.has(name)) {
      throw new BackupError(`Backup contains a duplicate entry: "${name}"`);
    }
    if (
      localOffset + 30 > bytes.length ||
      view.getUint32(localOffset, true) !== 0x04034b50
    ) {
      throw new BackupError(
        `Corrupt ZIP backup (bad local header for "${name}")`,
      );
    }
    const localNameLen = view.getUint16(localOffset + 26, true);
    const localExtraLen = view.getUint16(localOffset + 28, true);
    const dataStart = localOffset + 30 + localNameLen + localExtraLen;
    const packed = bytes.subarray(dataStart, dataStart + compressedSize);
    if (packed.length !== compressedSize) {
      throw new BackupError(`Truncated ZIP backup at entry "${name}"`);
    }
    let data: Uint8Array;
    if (method === ZIP_METHOD_STORE) {
      data = new Uint8Array(packed);
    } else if (method === ZIP_METHOD_DEFLATE) {
      data = await inflateRaw(packed);
    } else {
      throw new BackupError(
        `Unsupported ZIP compression method ${method} for "${name}"`,
      );
    }
    if (data.length !== uncompressedSize) {
      throw new BackupError(
        `Backup entry "${name}" has size ${data.length}, expected ${uncompressedSize}`,
      );
    }
    if (crc32(data) !== expectedCrc) {
      throw new BackupError(
        `Backup entry "${name}" failed its CRC check (corrupt backup)`,
      );
    }
    files.set(name, data);
    cursor += 46 + nameLen + extraLen + commentLen;
  }
  return files;
}

// ── Manifest + backup build ─────────────────────────────────────────

export interface BackupBuildOptions {
  readonly codeDraft?: CodeDraftForBackup | null;
  readonly excluded?: readonly BackupExcluded[];
}

/**
 * Snapshot the project files from a source (OPFS in production, a
 * fake in tests). `.tmp` atomic-write shadows are incomplete by
 * definition and are named as excluded instead of copied; a stale
 * root `backup-manifest.json` left by an earlier restore attempt is
 * likewise excluded (the manifest is regenerated here).
 */
export async function collectBackup(
  source: {
    listTree: () => Promise<readonly string[]>;
    loadBinary: (path: string) => Promise<Uint8Array>;
  },
  options: BackupBuildOptions = {},
): Promise<{
  files: Map<string, Uint8Array>;
  excluded: BackupExcluded[];
  codeDraftIncluded: boolean;
}> {
  const excluded: BackupExcluded[] = [...(options.excluded ?? [])];
  const files = new Map<string, Uint8Array>();
  for (const path of sortedPaths(await source.listTree())) {
    assertSafeBackupPath(path);
    if (path.endsWith(".tmp")) {
      excluded.push({
        path,
        reason: "incomplete atomic-write shadow (.tmp), not project data",
      });
      continue;
    }
    if (path === BACKUP_MANIFEST_PATH) {
      excluded.push({
        path,
        reason:
          "stale backup manifest in OPFS; a fresh manifest is written into the zip",
      });
      continue;
    }
    if (isEditorUiOpfsFile(path)) {
      excluded.push({
        path,
        reason:
          "editor UI preferences (dock layout/workspace presets), not project data",
      });
      continue;
    }
    files.set(path, await source.loadBinary(path));
  }
  let codeDraftIncluded = false;
  const draft = options.codeDraft ?? null;
  if (draft?.dirty) {
    assertSafeBackupPath(draft.opfsPath);
    // The live draft wins over the persisted copy: the persisted
    // file (if any) is replaced by the exact draft text, so the
    // restore reproduces the draft, not the last save.
    files.set(draft.opfsPath, textEncoder.encode(draft.content));
    codeDraftIncluded = true;
  }
  excluded.sort((a, b) =>
    `${a.path ?? ""}${a.reason}`.localeCompare(`${b.path ?? ""}${b.reason}`),
  );
  return { files, excluded, codeDraftIncluded };
}

export async function buildBackupManifest(
  files: ReadonlyMap<string, Uint8Array>,
  options: BackupBuildOptions & { readonly codeDraftIncluded?: boolean } = {},
): Promise<BackupManifest> {
  const entries: BackupFileEntry[] = [];
  for (const path of sortedPaths(files.keys())) {
    const data = files.get(path)!;
    entries.push({ path, bytes: data.length, sha256: await sha256Hex(data) });
  }
  const draft = options.codeDraft ?? null;
  return {
    format: BACKUP_FORMAT,
    version: BACKUP_FORMAT_VERSION,
    files: entries,
    codeDraft:
      options.codeDraftIncluded && draft ? { path: draft.opfsPath } : null,
    excluded: [...(options.excluded ?? [])],
  };
}

/** Serialize + zip a collected snapshot (project files + manifest). */
export async function buildProjectBackupZip(
  files: ReadonlyMap<string, Uint8Array>,
  options: BackupBuildOptions & { readonly codeDraftIncluded?: boolean } = {},
): Promise<Uint8Array> {
  const manifest = await buildBackupManifest(files, options);
  const manifestBytes = textEncoder.encode(
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  const entries: ZipEntryBytes[] = sortedPaths(
    new Set([...files.keys(), BACKUP_MANIFEST_PATH]),
  ).map((path) => ({
    path,
    data: path === BACKUP_MANIFEST_PATH ? manifestBytes : files.get(path)!,
  }));
  return buildDeterministicZip(entries);
}

// ── Whole-set validation (before any destination write) ─────────────

function parseBackupManifest(bytes: Uint8Array): BackupManifest {
  let parsed: unknown;
  try {
    parsed = JSON.parse(textDecoder.decode(bytes));
  } catch (e) {
    throw new BackupError(
      `Backup manifest is not valid JSON: ${e instanceof Error ? e.message : String(e)}`,
    );
  }
  const m = parsed as Partial<BackupManifest> | null;
  if (!m || typeof m !== "object") {
    throw new BackupError("Backup manifest is missing or malformed");
  }
  if (m.format !== BACKUP_FORMAT) {
    throw new BackupError(
      `Not a Bevy 2D project backup (format "${String(m.format)}", expected "${BACKUP_FORMAT}")`,
    );
  }
  if (m.version !== BACKUP_FORMAT_VERSION) {
    throw new BackupError(
      `Unsupported backup version ${String(m.version)} (expected ${BACKUP_FORMAT_VERSION})`,
    );
  }
  if (!Array.isArray(m.files)) {
    throw new BackupError("Backup manifest has no file list");
  }
  for (const f of m.files) {
    if (
      !f ||
      typeof f.path !== "string" ||
      typeof f.bytes !== "number" ||
      typeof f.sha256 !== "string"
    ) {
      throw new BackupError("Backup manifest file entry is malformed");
    }
    assertSafeBackupPath(f.path);
    if (f.path === BACKUP_MANIFEST_PATH) {
      throw new BackupError("Backup manifest lists itself as a project file");
    }
  }
  return {
    format: m.format,
    version: m.version,
    files: m.files,
    codeDraft:
      m.codeDraft && typeof m.codeDraft.path === "string"
        ? { path: m.codeDraft.path }
        : null,
    excluded: Array.isArray(m.excluded) ? m.excluded : [],
  };
}

/**
 * Validate a complete backup set before the destination is touched:
 * zip integrity (CRC/size), path confinement, no duplicates or
 * case-insensitive collisions, manifest format/version, every
 * manifest file present with matching SHA-256/size, no unlisted zip
 * entries, `project.json` present with `version` + `scenes`, and
 * every `.json` entry parsing (the TASK-40/G2 document invariant).
 * Throws `BackupError` naming the first defect; callers write
 * nothing until this resolves.
 */
export async function validateBackup(
  zipBytes: Uint8Array,
): Promise<ValidatedBackup> {
  const entries = await readBackupZip(zipBytes);
  for (const path of entries.keys()) {
    assertSafeBackupPath(path);
  }
  const byLower = new Map<string, string>();
  for (const path of entries.keys()) {
    const lower = path.toLowerCase();
    const prior = byLower.get(lower);
    if (prior && prior !== path) {
      throw new BackupError(
        `Backup paths collide case-insensitively: "${prior}" and "${path}"`,
      );
    }
    byLower.set(lower, path);
  }
  const manifestBytes = entries.get(BACKUP_MANIFEST_PATH);
  if (!manifestBytes) {
    throw new BackupError(
      `Backup has no ${BACKUP_MANIFEST_PATH}; refusing to guess its contents`,
    );
  }
  const manifest = parseBackupManifest(manifestBytes);

  const problems: string[] = [];
  const listed = new Set<string>();
  for (const entry of manifest.files) {
    listed.add(entry.path);
    const data = entries.get(entry.path);
    if (!data) {
      problems.push(`manifest file missing from zip: "${entry.path}"`);
      continue;
    }
    if (data.length !== entry.bytes) {
      problems.push(
        `size mismatch for "${entry.path}" (zip ${data.length}, manifest ${entry.bytes})`,
      );
      continue;
    }
    const digest = await sha256Hex(data);
    if (digest !== entry.sha256.toLowerCase()) {
      problems.push(`SHA-256 mismatch for "${entry.path}" (corrupt backup)`);
    }
  }
  for (const path of entries.keys()) {
    if (path !== BACKUP_MANIFEST_PATH && !listed.has(path)) {
      problems.push(`zip entry not listed in manifest: "${path}"`);
    }
  }
  if (problems.length > 0) {
    throw new BackupError(
      `Invalid project backup — nothing was imported: ${problems.join("; ")}`,
    );
  }

  const files = new Map<string, Uint8Array>();
  for (const path of entries.keys()) {
    if (path !== BACKUP_MANIFEST_PATH) files.set(path, entries.get(path)!);
  }
  const projectBytes = files.get("project.json");
  if (!projectBytes) {
    throw new BackupError(
      "Backup has no project.json; refusing to import a project without one",
    );
  }
  let project: unknown;
  try {
    project = JSON.parse(textDecoder.decode(projectBytes));
  } catch (e) {
    throw new BackupError(
      `project.json in the backup is not valid JSON: ${e instanceof Error ? e.message : String(e)}`,
    );
  }
  const p = project as { version?: unknown; scenes?: unknown } | null;
  if (
    !p ||
    typeof p !== "object" ||
    !("version" in p) ||
    !Array.isArray(p.scenes)
  ) {
    throw new BackupError(
      "project.json in the backup lacks the expected version/scenes fields",
    );
  }
  for (const [path, data] of files) {
    if (!path.endsWith(".json")) continue;
    try {
      JSON.parse(textDecoder.decode(data));
    } catch (e) {
      throw new BackupError(
        `Backup file "${path}" is not valid JSON: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  }
  if (manifest.codeDraft) {
    assertSafeBackupPath(manifest.codeDraft.path);
    if (!files.has(manifest.codeDraft.path)) {
      throw new BackupError(
        `Backup manifest names a code draft that is not in the zip: "${manifest.codeDraft.path}"`,
      );
    }
  }
  return { manifest, files };
}

// ── Restore (post-validation writes only) ───────────────────────────

export interface BackupDestination {
  listTree: () => Promise<readonly string[]>;
  saveBinary: (path: string, bytes: Uint8Array) => Promise<void>;
  deleteFile: (path: string) => Promise<void>;
}

/** Total payload bytes of a validated backup. */
export function backupPayloadBytes(validated: ValidatedBackup): number {
  let total = 0;
  for (const data of validated.files.values()) total += data.length;
  return total;
}

/**
 * Fail before writing when the origin quota cannot hold the payload
 * (best-effort: browsers without `storage.estimate` skip the check
 * rather than block a restore they might complete).
 */
export async function ensureStorageQuota(totalBytes: number): Promise<void> {
  const storage = (globalThis.navigator as Navigator | undefined)?.storage;
  if (!storage?.estimate) return;
  const { usage = 0, quota = 0 } = await storage.estimate();
  if (quota > 0 && usage + totalBytes > quota) {
    throw new BackupError(
      `Not enough browser storage for this backup (needs ${totalBytes} bytes, about ${quota - usage} free in this origin) — free space or export the current project first; nothing was imported`,
    );
  }
}

/**
 * Write a validated backup into the destination: every backup file
 * (in sorted order), then delete destination files the backup does
 * not contain (stale scenes/assets from the replaced project).
 * Only ever called after `validateBackup` + quota check, so an
 * invalid/cancelled/no-space import alters nothing.
 */
export async function restoreProjectFiles(
  destination: BackupDestination,
  validated: ValidatedBackup,
): Promise<{ written: number; deleted: number }> {
  let written = 0;
  for (const path of sortedPaths(validated.files.keys())) {
    await destination.saveBinary(path, validated.files.get(path)!);
    written += 1;
  }
  let deleted = 0;
  for (const path of await destination.listTree()) {
    // Editor UI state (dock-prefs.json) survives a restore: it is
    // not project data and the backup intentionally does not carry it.
    if (isEditorUiOpfsFile(path)) continue;
    if (!validated.files.has(path)) {
      await destination.deleteFile(path);
      deleted += 1;
    }
  }
  return { written, deleted };
}

// ── Browser OPFS glue (production bridges) ──────────────────────────

interface OpfsBridgeShape {
  opfs_list_tree?: (
    path: string,
  ) => Promise<{ ok: boolean; value?: string[]; error?: string }>;
  opfs_load_binary?: (
    path: string,
  ) => Promise<{ ok: boolean; value?: Uint8Array; error?: string }>;
  opfs_save_binary?: (
    path: string,
    contents: Uint8Array,
  ) => Promise<{ ok: boolean; error?: string }>;
  opfs_delete_file?: (path: string) => Promise<{ ok: boolean; error?: string }>;
}

function opfsBridges(): Required<OpfsBridgeShape> {
  const w = globalThis.window as unknown as OpfsBridgeShape | undefined;
  if (
    !w?.opfs_list_tree ||
    !w.opfs_load_binary ||
    !w.opfs_save_binary ||
    !w.opfs_delete_file
  ) {
    throw new BackupError(
      "OPFS bridges are not available in this browser (Origin Private File System required)",
    );
  }
  return w as Required<OpfsBridgeShape>;
}

export async function listOpfsProjectFiles(): Promise<string[]> {
  const result = await opfsBridges().opfs_list_tree("");
  if (!result.ok) {
    throw new BackupError(
      `Could not list the OPFS project: ${result.error ?? "unknown error"}`,
    );
  }
  return result.value ?? [];
}

export interface ExportBackupResult {
  readonly fileCount: number;
  readonly zipBytes: number;
  readonly excluded: readonly BackupExcluded[];
  readonly codeDraftPath: string | null;
}

/**
 * Export the OPFS project as a downloadable backup zip. When a
 * dirty scene is named, its unsaved session edits are excluded by
 * name (the last saved scene file is what OPFS holds); a dirty code
 * draft is folded in instead of excluded.
 */
export async function exportProjectBackupToBrowser(options: {
  codeDraft?: CodeDraftForBackup | null;
  dirtySceneName?: string | null;
}): Promise<ExportBackupResult> {
  const bridges = opfsBridges();
  const excluded: BackupExcluded[] = [];
  if (options.dirtySceneName) {
    excluded.push({
      reason: `unsaved changes in scene "${options.dirtySceneName}" live only in the editor session until the scene is saved — the last saved scene file is included instead`,
    });
  }
  const collected = await collectBackup(
    {
      listTree: () => listOpfsProjectFiles(),
      loadBinary: async (path) => {
        const result = await bridges.opfs_load_binary(path);
        if (!result.ok || !result.value) {
          throw new BackupError(
            `Could not read "${path}" from OPFS: ${result.error ?? "unknown error"}`,
          );
        }
        return result.value;
      },
    },
    { codeDraft: options.codeDraft ?? null, excluded },
  );
  const zip = await buildProjectBackupZip(collected.files, {
    codeDraft: options.codeDraft ?? null,
    codeDraftIncluded: collected.codeDraftIncluded,
    excluded: collected.excluded,
  });
  const blob = new Blob([zip as BlobPart], { type: "application/zip" });
  const url = URL.createObjectURL(blob);
  try {
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = BACKUP_DOWNLOAD_NAME;
    anchor.click();
  } finally {
    URL.revokeObjectURL(url);
  }
  return {
    fileCount: collected.files.size,
    zipBytes: zip.length,
    excluded: collected.excluded,
    codeDraftPath: collected.codeDraftIncluded
      ? (options.codeDraft?.opfsPath ?? null)
      : null,
  };
}

/** Write a validated backup into OPFS (destination replacement). */
export async function restoreBackupToOpfs(
  validated: ValidatedBackup,
): Promise<{ written: number; deleted: number }> {
  const bridges = opfsBridges();
  return restoreProjectFiles(
    {
      listTree: () => listOpfsProjectFiles(),
      saveBinary: async (path, bytes) => {
        const result = await bridges.opfs_save_binary(path, bytes);
        if (!result.ok) {
          throw new BackupError(
            `Could not write "${path}" to OPFS: ${result.error ?? "unknown error"}`,
          );
        }
      },
      deleteFile: async (path) => {
        const result = await bridges.opfs_delete_file(path);
        if (!result.ok) {
          throw new BackupError(
            `Could not remove stale file "${path}" from OPFS: ${result.error ?? "unknown error"}`,
          );
        }
      },
    },
    validated,
  );
}
