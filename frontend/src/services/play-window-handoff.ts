/**
 * TASK-581 (PG-08 R16): explicit handoff of a precise project
 * revision to the local host for the native `play-window` player
 * (TASK-575).
 *
 * The browser project lives in this origin's OPFS; it is NOT a
 * native directory, and a web page must never silently connect to
 * a host service or execute anything. The installed Studio exposes
 * no host channel today (`serve-bundle.mjs` is static GET/HEAD
 * only and `bevy2d open` just execs it), so the honest cut is the
 * explicit one: the user confirms in the GUI, a downloadable
 * package (the project files exactly as stored, plus a
 * `play-window-handoff.json` manifest naming the transferred
 * revision and its SHA-256 hashes) is produced, and the GUI shows
 * the exact `play-window` command to run in a terminal. Nothing
 * is launched, connected or executed from the page.
 *
 * Revision choices (AC1), all read-only against OPFS/session:
 *  - `saved`: the files exactly as persisted in OPFS.
 *  - `snapshot`: the persisted files with the current scene
 *    document (read via `get_scene_snapshot`) overlaid in the
 *    package only — the draft, its dirty state and undo history
 *    are never mutated, and nothing is written back to OPFS.
 *  - `saved-after-save`: the caller saved first (existing save
 *    flow, receipt-confirmed) and then collects OPFS again.
 *
 * Target scene (AC1/AC2):
 *  - `current-scene`: the open scene (snapshot identity in
 *    snapshot mode; registry identity in saved modes).
 *  - `project-start`: `project.json`'s `active_scene`, resolved
 *    against the scene files in the package through the
 *    shared `scene-resolver` (TASK-672): exact scene_id, then
 *    exact path, then unique alias (scene name or file stem);
 *    a same-category collision is ambiguous and never resolved
 *    by candidate order. When it does not resolve (or is
 *    ambiguous), the first scene listed in `project.json
 *    scenes[]` (then the first scene file) is used AND the
 *    fallback is recorded in the manifest/`startResolution`
 *    — never a silent substitution.
 */

import {
  assertSafeBackupPath,
  buildDeterministicZip,
  collectBackup,
  listOpfsProjectFiles,
  sha256Hex,
  type BackupFileEntry,
  type CodeDraftForBackup,
} from "./project-backup";
import {
  resolveSceneToken,
  sceneResolutionViaLabel,
} from "./scene-resolver";

export type PlayWindowHandoffMode = "current-scene" | "project-start";

export type PlayWindowRevisionKind = "saved" | "snapshot" | "saved-after-save";

export const PLAY_WINDOW_HANDOFF_FORMAT = "bevy2d-play-window-handoff";
export const PLAY_WINDOW_HANDOFF_VERSION = 1;
export const PLAY_WINDOW_HANDOFF_MANIFEST_PATH = "play-window-handoff.json";
export const PLAY_WINDOW_PACKAGE_NAME = "bevy2d-play-window.zip";
export const PLAY_WINDOW_EXTRACT_DIR = "bevy2d-play-window-files";

export class PlayWindowHandoffError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "PlayWindowHandoffError";
  }
}

/** Source seam (OPFS in production, a fake in headless proofs). */
export interface PlayWindowSource {
  listTree: () => Promise<readonly string[]>;
  loadBinary: (path: string) => Promise<Uint8Array>;
}

export interface PlayWindowHandoffManifest {
  readonly format: string;
  readonly version: number;
  readonly mode: PlayWindowHandoffMode;
  readonly revision: PlayWindowRevisionKind;
  readonly targetScenePath: string;
  readonly targetSceneId: string | null;
  readonly targetSceneName: string | null;
  /** How `project-start` resolved; null for `current-scene`. */
  readonly startResolution: string | null;
  readonly files: readonly BackupFileEntry[];
  readonly excluded: readonly {
    readonly path?: string;
    readonly reason: string;
  }[];
}

export interface PlayWindowPackage {
  readonly zipBytes: Uint8Array;
  readonly manifest: PlayWindowHandoffManifest;
  /** SHA-256 of the exact zip bytes the user downloads. */
  readonly packageSha256: string;
  /** SHA-256 of the target scene file inside the package. */
  readonly sceneSha256: string;
  readonly scenePath: string;
  readonly sceneId: string | null;
  readonly sceneName: string | null;
  readonly fileCount: number;
  readonly downloadName: string;
  /** Copy-paste terminal command (verify → extract → play-window). */
  readonly command: string;
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

interface SceneCandidate {
  path: string;
  sceneId: string | null;
  name: string | null;
}

function parseSceneCandidate(
  path: string,
  bytes: Uint8Array,
): SceneCandidate | null {
  if (!path.endsWith(".scene.json")) return null;
  try {
    const doc = JSON.parse(textDecoder.decode(bytes)) as {
      scene_id?: unknown;
      name?: unknown;
    };
    if (!doc || typeof doc !== "object" || Array.isArray(doc)) return null;
    return {
      path,
      sceneId:
        typeof doc.scene_id === "string" && doc.scene_id ? doc.scene_id : null,
      name: typeof doc.name === "string" && doc.name ? doc.name : null,
    };
  } catch {
    return null;
  }
}

/** Package-only path for a never-saved scene's snapshot overlay. */
export function snapshotScenePath(
  name: string | null,
  sceneId: string | null,
): string {
  const raw = (name ?? sceneId ?? "snapshot").trim();
  const stem = raw
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/^[.-]+/, "")
    .replace(/[.]+$/, "")
    .replace(/-+$/, "");
  const safe = stem.length > 0 ? stem : "snapshot";
  const path = `scenes/${safe}.scene.json`;
  assertSafeBackupPath(path);
  return path;
}

function shellQuote(value: string): string {
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

interface ProjectJsonShape {
  name?: unknown;
  scenes?: unknown;
  active_scene?: unknown;
}

function parseProjectJson(
  bytes: Uint8Array | undefined,
): ProjectJsonShape | null {
  if (!bytes) return null;
  try {
    const parsed = JSON.parse(textDecoder.decode(bytes)) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
      return null;
    return parsed as ProjectJsonShape;
  } catch {
    return null;
  }
}

/**
 * TASK-672: resolve the first token that resolves, through
 * the shared resolver (exact ID → exact path → unique alias).
 * An ambiguous token is an explicit error naming the
 * colliding scenes — never the first candidate in input
 * order. Returns undefined when no token resolves.
 */
function pickSceneByTokens(
  candidates: readonly SceneCandidate[],
  tokens: readonly (string | null | undefined)[],
  ambiguousTail: string,
): SceneCandidate | undefined {
  for (const token of tokens) {
    if (!token) continue;
    const resolution = resolveSceneToken(candidates, token);
    if (resolution.kind === "ambiguous") {
      throw new PlayWindowHandoffError(
        `"${token}" matches ${resolution.candidates.length} scenes by ${sceneResolutionViaLabel(resolution.via)} (${resolution.candidates.map((c) => c.path).join(", ")}) — ambiguous, so nothing was downloaded. ${ambiguousTail}`,
      );
    }
    if (resolution.kind === "resolved") return resolution.candidate;
  }
  return undefined;
}

function resolveProjectStart(
  candidates: readonly SceneCandidate[],
  project: ProjectJsonShape | null,
): { candidate: SceneCandidate; resolution: string } {
  if (candidates.length === 0) {
    throw new PlayWindowHandoffError(
      "This project has no scene files to start from — save a scene first, then prepare the native-window package again.",
    );
  }
  const declared =
    typeof project?.active_scene === "string" && project.active_scene
      ? project.active_scene
      : null;
  // Why the declared start did not resolve, when it did not:
  // the fallback resolution strings below record it verbatim.
  let declaredFailure: string | null = null;
  if (declared) {
    const resolution = resolveSceneToken(candidates, declared);
    if (resolution.kind === "resolved") {
      return {
        candidate: resolution.candidate,
        resolution: `project.json active_scene "${declared}"`,
      };
    }
    declaredFailure =
      resolution.kind === "ambiguous"
        ? `project.json active_scene "${declared}" is ambiguous (matches ${resolution.candidates.map((c) => c.path).join(", ")} by ${sceneResolutionViaLabel(resolution.via)})`
        : `project.json active_scene "${declared}" does not resolve to a scene file in this package`;
  }
  const listed = Array.isArray(project?.scenes)
    ? project.scenes.filter(
        (s): s is string => typeof s === "string" && s.length > 0,
      )
    : [];
  for (const token of listed) {
    const resolution = resolveSceneToken(candidates, token);
    if (resolution.kind === "resolved") {
      return {
        candidate: resolution.candidate,
        resolution: declaredFailure
          ? `${declaredFailure}; using the first resolvable scene listed in project.json scenes[] ("${token}")`
          : `project.json declares no active_scene; using the first resolvable scene listed in project.json scenes[] ("${token}")`,
      };
    }
  }
  const first = [...candidates].sort((a, b) => a.path.localeCompare(b.path))[0];
  return {
    candidate: first,
    resolution: declaredFailure
      ? `${declaredFailure}; using the first scene file ("${first.path}")`
      : `project.json declares no active_scene or scenes[]; using the first scene file ("${first.path}")`,
  };
}

export interface BuildPlayWindowPackageOptions {
  readonly mode: PlayWindowHandoffMode;
  readonly revision: PlayWindowRevisionKind;
  /** Current scene document JSON; required when revision is "snapshot". */
  readonly snapshotSceneJson?: string | null;
  /** Registry identity of the open scene (saved modes, current-scene). */
  readonly currentSceneId?: string | null;
  readonly currentSceneName?: string | null;
  /** Dirty code draft folded over its persisted source (backup parity). */
  readonly codeDraft?: CodeDraftForBackup | null;
}

/**
 * Build the downloadable handoff package for one precise revision.
 * Reads only: OPFS files (via `source`) plus, in snapshot mode, the
 * caller-supplied current document JSON. Never writes anywhere.
 */
export async function buildPlayWindowPackage(
  source: PlayWindowSource,
  options: BuildPlayWindowPackageOptions,
): Promise<PlayWindowPackage> {
  const collected = await collectBackup(source, {
    codeDraft: options.codeDraft ?? null,
  });
  const files = new Map<string, Uint8Array>(collected.files);

  // Snapshot overlay (package only): apply BEFORE target
  // resolution so `project-start` sees the snapshot too when the
  // start scene IS the current scene (declared in the manifest's
  // revision field), and `current-scene` finds it by scene_id.
  let snapshotIdentity: { sceneId: string | null; name: string | null } | null =
    null;
  if (options.revision === "snapshot") {
    const json = options.snapshotSceneJson ?? null;
    if (!json) {
      throw new PlayWindowHandoffError(
        "No current scene document is available for a temporary snapshot — open a scene, or save first and package the saved revision.",
      );
    }
    let doc: { scene_id?: unknown; name?: unknown };
    try {
      doc = JSON.parse(json) as { scene_id?: unknown; name?: unknown };
    } catch (e) {
      throw new PlayWindowHandoffError(
        `The current scene document is not valid JSON, so no snapshot package can be built: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
    if (!doc || typeof doc !== "object" || Array.isArray(doc)) {
      throw new PlayWindowHandoffError(
        "No current scene document is available for a temporary snapshot — open a scene, or save first and package the saved revision.",
      );
    }
    snapshotIdentity = {
      sceneId:
        typeof doc.scene_id === "string" && doc.scene_id ? doc.scene_id : null,
      name: typeof doc.name === "string" && doc.name ? doc.name : null,
    };
    const bytes = textEncoder.encode(json.endsWith("\n") ? json : `${json}\n`);
    const candidatesBefore = [...files.entries()]
      .map(([p, b]) => parseSceneCandidate(p, b))
      .filter((c): c is SceneCandidate => c !== null);
    const byId = snapshotIdentity.sceneId
      ? resolveSceneToken(candidatesBefore, snapshotIdentity.sceneId)
      : null;
    const overlayPath =
      byId?.kind === "resolved"
        ? byId.candidate.path
        : snapshotScenePath(snapshotIdentity.name, snapshotIdentity.sceneId);
    assertSafeBackupPath(overlayPath);
    files.set(overlayPath, bytes);
  }

  const candidates = [...files.entries()]
    .map(([p, b]) => parseSceneCandidate(p, b))
    .filter((c): c is SceneCandidate => c !== null);
  const project = parseProjectJson(files.get("project.json"));

  let target: SceneCandidate;
  let startResolution: string | null = null;
  if (options.mode === "current-scene") {
    if (options.revision === "snapshot") {
      const found = pickSceneByTokens(
        candidates,
        [snapshotIdentity?.sceneId, snapshotIdentity?.name],
        "Save the scene first and retry.",
      );
      if (!found) {
        throw new PlayWindowHandoffError(
          "The temporary snapshot did not resolve to a scene file in the package — nothing was downloaded; save the scene first and retry.",
        );
      }
      target = found;
    } else {
      const hit = pickSceneByTokens(
        candidates,
        [options.currentSceneId, options.currentSceneName],
        "Save the scene first, or use a temporary snapshot.",
      );
      if (!hit) {
        throw new PlayWindowHandoffError(
          `Could not find the saved file for the current scene "${options.currentSceneName ?? options.currentSceneId ?? "?"}" in this origin's storage — save the scene first, or use a temporary snapshot.`,
        );
      }
      target = hit;
    }
  } else {
    const resolved = resolveProjectStart(candidates, project);
    target = resolved.candidate;
    startResolution = resolved.resolution;
  }

  const sceneBytes = files.get(target.path);
  if (!sceneBytes) {
    throw new PlayWindowHandoffError(
      `Internal error: target scene "${target.path}" is missing from the package — nothing was downloaded.`,
    );
  }

  const entries: BackupFileEntry[] = [];
  for (const path of [...files.keys()].sort((a, b) => a.localeCompare(b))) {
    const data = files.get(path)!;
    entries.push({ path, bytes: data.length, sha256: await sha256Hex(data) });
  }

  const manifest: PlayWindowHandoffManifest = {
    format: PLAY_WINDOW_HANDOFF_FORMAT,
    version: PLAY_WINDOW_HANDOFF_VERSION,
    mode: options.mode,
    revision: options.revision,
    targetScenePath: target.path,
    targetSceneId: target.sceneId,
    targetSceneName: target.name,
    startResolution,
    files: entries,
    excluded: collected.excluded,
  };
  const manifestBytes = textEncoder.encode(
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  const zipBytes = buildDeterministicZip(
    [...entries.map((e) => e.path), PLAY_WINDOW_HANDOFF_MANIFEST_PATH]
      .sort((a, b) => a.localeCompare(b))
      .map((path) => ({
        path,
        data:
          path === PLAY_WINDOW_HANDOFF_MANIFEST_PATH
            ? manifestBytes
            : files.get(path)!,
      })),
  );
  const packageSha256 = await sha256Hex(zipBytes);
  const sceneSha256 = await sha256Hex(sceneBytes);
  const sceneArg = shellQuote(`${PLAY_WINDOW_EXTRACT_DIR}/${target.path}`);
  const command = [
    `sha256sum ${PLAY_WINDOW_PACKAGE_NAME}   # must print ${packageSha256}`,
    `rm -rf ${PLAY_WINDOW_EXTRACT_DIR} && mkdir ${PLAY_WINDOW_EXTRACT_DIR} && unzip -o ${PLAY_WINDOW_PACKAGE_NAME} -d ${PLAY_WINDOW_EXTRACT_DIR}`,
    `play-window --scene ${sceneArg} --project ${PLAY_WINDOW_EXTRACT_DIR}`,
  ].join("\n");

  return {
    zipBytes,
    manifest,
    packageSha256,
    sceneSha256,
    scenePath: target.path,
    sceneId: target.sceneId,
    sceneName: target.name,
    fileCount: files.size,
    downloadName: PLAY_WINDOW_PACKAGE_NAME,
    command,
  };
}

// ── Production OPFS source + browser download ───────────────────────

interface OpfsReadBridges {
  opfs_load_binary: (
    path: string,
  ) => Promise<{ ok: boolean; value?: Uint8Array; error?: string }>;
}

function opfsReadBridges(): OpfsReadBridges {
  const w = globalThis.window as unknown as OpfsReadBridges | undefined;
  if (!w?.opfs_load_binary) {
    throw new PlayWindowHandoffError(
      "OPFS bridges are not available in this browser (Origin Private File System required) — no package was built.",
    );
  }
  return w;
}

/** Build the package from this origin's OPFS project (read-only). */
export async function buildPlayWindowPackageFromOpfs(
  options: BuildPlayWindowPackageOptions,
): Promise<PlayWindowPackage> {
  const bridges = opfsReadBridges();
  return buildPlayWindowPackage(
    {
      listTree: () => listOpfsProjectFiles(),
      loadBinary: async (path) => {
        const result = await bridges.opfs_load_binary(path);
        if (!result.ok || !result.value) {
          throw new PlayWindowHandoffError(
            `Could not read "${path}" from this origin's storage: ${result.error ?? "unknown error"}`,
          );
        }
        return result.value;
      },
    },
    options,
  );
}

/** User choice when the current scene has unsaved edits (AC1). */
export type PlayWindowDirtyChoice = "save-first" | "snapshot";

/** Everything the GUI shows after a package was downloaded. */
export interface PlayWindowResultInfo {
  readonly mode: PlayWindowHandoffMode;
  readonly revision: PlayWindowRevisionKind;
  readonly scenePath: string;
  readonly sceneId: string | null;
  readonly sceneName: string | null;
  readonly startResolution: string | null;
  readonly fileCount: number;
  readonly packageSha256: string;
  readonly sceneSha256: string;
  readonly downloadName: string;
  readonly command: string;
}

/** GUI dialog state machine for the native-window handoff. */
export type PlayWindowDialogState =
  | { readonly kind: "closed" }
  | { readonly kind: "choose"; readonly mode: PlayWindowHandoffMode }
  | { readonly kind: "working"; readonly mode: PlayWindowHandoffMode }
  | { readonly kind: "done"; readonly result: PlayWindowResultInfo }
  | {
      readonly kind: "error";
      readonly mode: PlayWindowHandoffMode;
      readonly message: string;
    };

export function playWindowResultInfo(
  pkg: PlayWindowPackage,
): PlayWindowResultInfo {
  return {
    mode: pkg.manifest.mode,
    revision: pkg.manifest.revision,
    scenePath: pkg.scenePath,
    sceneId: pkg.sceneId,
    sceneName: pkg.sceneName,
    startResolution: pkg.manifest.startResolution,
    fileCount: pkg.fileCount,
    packageSha256: pkg.packageSha256,
    sceneSha256: pkg.sceneSha256,
    downloadName: pkg.downloadName,
    command: pkg.command,
  };
}

/** Trigger the browser download of a built package. */
export function downloadPlayWindowPackage(pkg: PlayWindowPackage): void {
  const blob = new Blob([pkg.zipBytes as BlobPart], {
    type: "application/zip",
  });
  const url = URL.createObjectURL(blob);
  try {
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = pkg.downloadName;
    anchor.click();
  } finally {
    URL.revokeObjectURL(url);
  }
}
