/**
 * TASK-586 (PG-09 R16): create, run and share the chosen version
 * from Build Game / Export Game in the GUI.
 *
 * The browser page cannot run the native builders
 * (`editor-build-cli build|export|verify`, TASK-580/582), open a
 * host folder, or know the host disk — and this module never
 * pretends otherwise (TASK-581 honesty inherited). What the GUI
 * really owns is the *choice*: destination + distribution
 * profile/target, the start scene from the ordered scene list
 * (icon, name, version, size estimate per scene), and one
 * precise project revision packaged exactly as stored in this
 * origin's OPFS. Confirming (the "Prepare build package
 * download" button, TASK-603) downloads that
 * package plus the exact native commands — build, build with
 * `--run`, open-folder, and export-by-immutable-id — and the
 * package manifest records the plan fingerprint before/after,
 * so a project that changed while the package was prepared is
 * flagged, never silently packaged as if it were the revision
 * the user reviewed.
 *
 * Pure/read-only against its source seam (OPFS in production, a
 * fake in the node proof): nothing here writes to OPFS, mutates
 * the draft, or launches anything.
 *
 * TASK-618 (L17-17): transfer receipts are provenance, never
 * playable data. A stale handoff/backup manifest found in
 * storage is stripped from the collected files before hashing,
 * planning and packing (recorded in `excluded` instead), so
 * the same scenes with or without receipts — or with editor
 * panel prefs present/absent — share one fingerprint; the
 * fresh manifest at the package root remains the external
 * traceability record and never ships as project data.
 *
 * TASK-641: ONE build fingerprint definition, owned by the Rust
 * `game.plan` contract (`doctor/game_plan.rs` + `editor-model`
 * `revision_of_json_value`): SHA-256 of the compact canonical
 * JSON object mapping each playable input path to its content
 * SHA-256, keys sorted bytewise. This builder consumes that
 * same definition byte for byte — the previous `path:sha256`
 * lines form was a second algorithm and its revision never
 * matched the host plan (TASK-639 evidence: TS 1e3a733a… vs
 * Rust 8716dd9a… on platformer-minimal), so a session
 * `build.execute` could only fail `revision_conflict`.
 * Playable inputs mirror the Rust snapshot: every collected
 * `.json` file, plus non-JSON files referenced from those
 * documents (Rust `resolve_resource` candidate order:
 * `resources/<ref>`, `<ref>`, unique `/<ref>` suffix) — the
 * lazy reads of the plan's dependency walk. Transfer
 * receipts and editor prefs stay outside (TASK-618, above,
 * on both sides). Known limit, fail-safe by construction:
 * Rust also records `"<absent>"` inputs for *unresolved*
 * references (missing resource/asset/logic/template paths);
 * those projects are blocked plans the host refuses anyway,
 * and the TS fingerprint then diverges toward
 * `revision_conflict` instead of ever falsely matching.
 * Equality is guaranteed for projects whose references all
 * resolve — the buildable case `build.execute` acts on.
 *
 * TASK-672 (R25-02): start-scene tokens resolve through the
 * shared `scene-resolver` (exact ID → exact path → unique
 * alias, same-category collisions rejected), never by the
 * first candidate in input order — see that module for the
 * documented order and its Rust `game.plan` parity.
 *
 * TASK-791: the Entrega (Build/Export) dialog tracks ONE build
 * by ID from preparation to export. The plan now also carries
 * the two opening facts the Rust `game.plan` derives but the
 * web plan used to omit: the campaign manifest (root-level
 * JSON with `levels[].id`; entry = first level, mirroring the
 * Rust snapshot detection) and dependency diagnostics for the
 * dynamic-resource channel (`assets`/`resources`/`files`/
 * `dynamic_resources` string payloads — Rust
 * `collect_dynamic_refs` + `resolve_resource` candidate order;
 * unresolved references are blocking `missing_dependency`
 * diagnostics, exactly the channel the native plan blocks
 * on). The exact native build commands pin
 * `--expected-revision <plan fingerprint>` so a host build of
 * an extracted package refuses a stale revision instead of
 * silently building whatever moved (TASK-587 optimistic
 * concurrency, TASK-791 AC2/AC3). `buildExportPendingHostRequest`
 * names the still-pending native assembly while no host is
 * linked: `executed: false`, never a success claim.
 */

import {
  assertSafeBackupPath,
  BACKUP_MANIFEST_PATH,
  buildDeterministicZip,
  collectBackup,
  listOpfsProjectFiles,
  sha256Hex,
  type BackupExcluded,
  type BackupFileEntry,
} from "./project-backup";
import { resolveSceneToken, sceneResolutionViaLabel } from "./scene-resolver";

export type BuildExportMode = "build" | "export";

export type BuildExportPhase = "collect" | "order" | "hash" | "pack" | "verify";

export const BUILD_EXPORT_PHASES: readonly BuildExportPhase[] = [
  "collect",
  "order",
  "hash",
  "pack",
  "verify",
];

export const BUILD_EXPORT_PHASE_LABELS: Record<BuildExportPhase, string> = {
  collect: "Collecting project files from this origin's storage",
  order: "Ordering scenes and resolving the start scene",
  hash: "Hashing every packaged file",
  pack: "Packing the build package and manifest",
  verify: "Re-checking that the project did not change",
};

export const BUILD_EXPORT_FORMAT = "bevy2d-build-export-handoff";
export const BUILD_EXPORT_VERSION = 1;
export const BUILD_EXPORT_MANIFEST_PATH = "build-export-handoff.json";
export const BUILD_EXPORT_PACKAGE_NAME = "bevy2d-build-export.zip";
export const BUILD_EXPORT_EXTRACT_DIR = "bevy2d-build-files";

/**
 * Root transfer receipts (TASK-618): handoff/backup manifests
 * are provenance records about a transfer, never project data.
 * `play-window-handoff.json` mirrors
 * `PLAY_WINDOW_HANDOFF_MANIFEST_PATH` in `play-window-handoff`;
 * `backup-manifest.json` is already excluded by `collectBackup`
 * with its own reason and is listed here so every receipt kind
 * is stripped by one rule. Mirrors the Rust
 * `NON_PLAYABLE_ROOT_PATHS` denylist in `game_plan`.
 */
export const TRANSFER_RECEIPT_PATHS: readonly string[] = [
  BUILD_EXPORT_MANIFEST_PATH,
  "play-window-handoff.json",
  BACKUP_MANIFEST_PATH,
];

/** Whether a root storage path is a transfer receipt (exact match). */
export function isTransferReceiptPath(path: string): boolean {
  return TRANSFER_RECEIPT_PATHS.includes(path);
}

/** Distribution profiles the CLI accepts as a plain name (TASK-577 defaults `desktop`). */
export const BUILD_EXPORT_PROFILES: readonly string[] = [
  "desktop",
  "release",
  "debug",
];

/** The only target the template supports today (TASK-580 Linux folder). */
export const BUILD_EXPORT_TARGETS: readonly string[] = ["linux"];

export class BuildExportHandoffError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "BuildExportHandoffError";
  }
}

/** Raised when the user cancels a running preparation (AC2). */
export class BuildExportCancelledError extends BuildExportHandoffError {
  constructor() {
    super("Build preparation cancelled by the user — nothing was downloaded.");
    this.name = "BuildExportCancelledError";
  }
}

/** Source seam (OPFS in production, a fake in headless proofs). */
export interface BuildExportSource {
  listTree: () => Promise<readonly string[]>;
  loadBinary: (path: string) => Promise<Uint8Array>;
}

export interface BuildExportSceneRow {
  readonly path: string;
  readonly sceneId: string | null;
  readonly name: string;
  readonly bytes: number;
  readonly sha256: string;
  /** Short content version shown in the list (first 8 hex of the file SHA-256). */
  readonly shortVersion: string;
  readonly isStart: boolean;
}

/** One navigable problem: what is wrong, and where it lives. */
export interface BuildExportDiagnostic {
  readonly code: string;
  readonly message: string;
  /** Store path the problem belongs to (the locate target), when applicable. */
  readonly originPath: string | null;
  /** In-file reference (e.g. `scenes[1]`), when applicable. */
  readonly originRef: string | null;
  readonly blocking: boolean;
}

/**
 * Campaign manifest detected in the collected files (TASK-791):
 * a root-level JSON object whose `levels` array carries
 * `{id, …}` entries — the Rust `game.plan` snapshot rule. The
 * native launcher starts at `entryLevelId` when the manifest
 * ships (it is collected as ordinary project data); the web
 * plan only reports it, it does not reorder scenes by the
 * campaign `next` chain.
 */
export interface BuildExportCampaignInfo {
  /** Store path of the campaign manifest. */
  readonly path: string;
  /** First level id — the campaign entry the player starts at. */
  readonly entryLevelId: string;
  /** Every level id in manifest order. */
  readonly levelIds: readonly string[];
}

export interface BuildExportPlan {
  readonly projectName: string;
  readonly projectVersion: string;
  /** Project icon shipped in the package, when one exists. */
  readonly iconPath: string | null;
  /** Campaign manifest, when the project carries one (TASK-791). */
  readonly campaign: BuildExportCampaignInfo | null;
  /** Scenes in distribution order: `project.json scenes[]` first, then the rest by path. */
  readonly scenes: readonly BuildExportSceneRow[];
  readonly startScenePath: string | null;
  readonly startResolution: string | null;
  /** Sum of every collected file's bytes — the size the package will carry. */
  readonly estimateBytes: number;
  readonly fileCount: number;
  /**
   * The Rust `game.plan` fingerprint (TASK-641): SHA-256 of the
   * canonical JSON map of playable inputs (see module header).
   * The host plan over the same project yields this exact value.
   */
  readonly fingerprint: string;
  /** Top-level entry names already present in this origin's storage. */
  readonly topLevelEntries: readonly string[];
  readonly diagnostics: readonly BuildExportDiagnostic[];
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

interface SceneCandidate {
  path: string;
  sceneId: string | null;
  name: string;
  bytes: number;
  sha256: string;
}

function parseSceneCandidate(
  path: string,
  bytes: Uint8Array,
  sha256: string,
): SceneCandidate | null {
  if (!path.endsWith(".scene.json")) return null;
  try {
    const doc = JSON.parse(textDecoder.decode(bytes)) as {
      scene_id?: unknown;
      name?: unknown;
    };
    if (!doc || typeof doc !== "object" || Array.isArray(doc)) return null;
    const stem = path.split("/").pop()!.slice(0, -".scene.json".length);
    return {
      path,
      sceneId:
        typeof doc.scene_id === "string" && doc.scene_id ? doc.scene_id : null,
      name: typeof doc.name === "string" && doc.name ? doc.name : stem,
      bytes: bytes.length,
      sha256,
    };
  } catch {
    return null;
  }
}

function isIconPath(path: string): boolean {
  const base = path.split("/").pop() ?? path;
  const lower = base.toLowerCase();
  return (
    lower === "icon.png" ||
    lower === "icon.svg" ||
    lower === "icon.ico" ||
    lower === "icon.webp"
  );
}

function shellQuote(value: string): string {
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

/** Short human size for the estimate lines (bytes, KiB, MiB). */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

/** Native slug rule (TASK-580): lowercase alnum + `-`, trimmed. */
export function slugifyProjectName(name: string): string {
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+/, "")
    .replace(/-+$/, "");
  return slug.length > 0 ? slug : "game";
}

export function defaultBuildDestination(projectName: string): string {
  return `dist/games/${slugifyProjectName(projectName)}`;
}

interface ProjectJsonShape {
  name?: unknown;
  version?: unknown;
  scenes?: unknown;
  active_scene?: unknown;
}

function parseProjectJson(
  bytes: Uint8Array | undefined,
): ProjectJsonShape | null {
  if (!bytes) return null;
  try {
    const parsed = JSON.parse(textDecoder.decode(bytes)) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return null;
    }
    return parsed as ProjectJsonShape;
  } catch {
    return null;
  }
}

/**
 * Order the scenes and resolve the start scene from already
 * collected bytes (path → bytes + sha256). Shared by the live
 * plan and by the package builder so both see the same order.
 */
function orderScenes(
  files: ReadonlyMap<string, Uint8Array>,
  hashes: ReadonlyMap<string, string>,
  selectedStartPath: string | null,
): {
  rows: SceneCandidate[];
  start: SceneCandidate | null;
  resolution: string | null;
  diagnostics: BuildExportDiagnostic[];
} {
  const candidates = [...files.entries()]
    .map(([p, b]) => parseSceneCandidate(p, b, hashes.get(p) ?? ""))
    .filter((c): c is SceneCandidate => c !== null);
  const project = parseProjectJson(files.get("project.json"));
  const diagnostics: BuildExportDiagnostic[] = [];

  // TASK-672: one shared resolver (exact ID → exact path →
  // unique alias; same-category collisions rejected as
  // ambiguous) — never the first candidate in input order.
  const resolveToken = (token: string) => resolveSceneToken(candidates, token);

  const listed = Array.isArray(project?.scenes)
    ? project.scenes.filter(
        (s): s is string => typeof s === "string" && s.length > 0,
      )
    : [];
  const ordered: SceneCandidate[] = [];
  const seen = new Set<string>();
  listed.forEach((token, index) => {
    const resolution = resolveToken(token);
    if (resolution.kind === "ambiguous") {
      diagnostics.push({
        code: "ambiguous_listed_scene",
        message: `project.json scenes[${index}] lists "${token}" but it matches ${resolution.candidates.length} scenes by ${sceneResolutionViaLabel(resolution.via)} (${resolution.candidates.map((c) => c.path).join(", ")}) — that entry is ambiguous and orders no scene. Give each scene a unique id, name and file stem, or list the exact scene_id/path.`,
        originPath: "project.json",
        originRef: `scenes[${index}]`,
        blocking: true,
      });
      return;
    }
    if (resolution.kind === "not-found") {
      diagnostics.push({
        code: "missing_listed_scene",
        message: `project.json scenes[${index}] lists "${token}" but no scene file in this package matches it — that scene will not ship. Restore the scene file or remove the entry.`,
        originPath: "project.json",
        originRef: `scenes[${index}]`,
        blocking: true,
      });
      return;
    }
    const hit = resolution.candidate;
    if (!seen.has(hit.path)) {
      seen.add(hit.path);
      ordered.push(hit);
    }
  });
  for (const candidate of [...candidates].sort((a, b) =>
    a.path.localeCompare(b.path),
  )) {
    if (!seen.has(candidate.path)) {
      seen.add(candidate.path);
      ordered.push(candidate);
    }
  }

  if (ordered.length === 0) {
    diagnostics.push({
      code: "no_scenes",
      message:
        "This project has no scene files to build from — save a scene first, then open Build Game again.",
      originPath: null,
      originRef: null,
      blocking: true,
    });
    return { rows: ordered, start: null, resolution: null, diagnostics };
  }

  if (selectedStartPath) {
    const hit = ordered.find((c) => c.path === selectedStartPath);
    if (hit) {
      return {
        rows: ordered,
        start: hit,
        resolution: `chosen in Build Game ("${hit.path}")`,
        diagnostics,
      };
    }
    diagnostics.push({
      code: "start_scene_missing",
      message: `The chosen start scene "${selectedStartPath}" is no longer in this project — the first ordered scene will start instead. Reopen Build Game to confirm the new order.`,
      originPath: selectedStartPath,
      originRef: null,
      blocking: false,
    });
  }

  const declared =
    typeof project?.active_scene === "string" && project.active_scene
      ? project.active_scene
      : null;
  // Why the declared start did not resolve, when it did not:
  // the fallback resolution strings below record it verbatim.
  let declaredFailure: string | null = null;
  if (declared) {
    const resolution = resolveToken(declared);
    if (resolution.kind === "resolved") {
      return {
        rows: ordered,
        start: resolution.candidate,
        resolution: `project.json active_scene "${declared}"`,
        diagnostics,
      };
    }
    if (resolution.kind === "ambiguous") {
      const paths = resolution.candidates.map((c) => c.path).join(", ");
      diagnostics.push({
        code: "ambiguous_start_scene",
        message: `project.json active_scene "${declared}" matches ${resolution.candidates.length} scenes by ${sceneResolutionViaLabel(resolution.via)} (${paths}) — ambiguous, so it cannot choose the start scene. Give each scene a unique id, name and file stem, or set active_scene to an exact scene_id/path.`,
        originPath: "project.json",
        originRef: "active_scene",
        blocking: false,
      });
      declaredFailure = `project.json active_scene "${declared}" is ambiguous (matches ${paths} by ${sceneResolutionViaLabel(resolution.via)})`;
    } else {
      declaredFailure = `project.json active_scene "${declared}" does not resolve to a scene file in this package`;
    }
  }
  let firstListed: SceneCandidate | undefined;
  for (const token of listed) {
    const resolution = resolveToken(token);
    if (resolution.kind === "resolved") {
      firstListed = resolution.candidate;
      break;
    }
  }
  if (firstListed) {
    return {
      rows: ordered,
      start: firstListed,
      resolution: declaredFailure
        ? `${declaredFailure}; using the first resolvable scene listed in project.json scenes[] ("${firstListed.path}")`
        : `project.json declares no active_scene; using the first resolvable scene listed in project.json scenes[] ("${firstListed.path}")`,
      diagnostics,
    };
  }
  const first = ordered[0];
  return {
    rows: ordered,
    start: first,
    resolution: declaredFailure
      ? `${declaredFailure}; using the first ordered scene ("${first.path}")`
      : `project.json declares no active_scene or scenes[]; using the first ordered scene ("${first.path}")`,
    diagnostics,
  };
}

/**
 * Bytewise (code-unit) path order — the Rust `BTreeMap` order
 * the canonical fingerprint serializes in. ASCII store paths
 * order identically under both; `localeCompare` must NOT be
 * used here (locale-dependent, and the old lines form's bug).
 */
function comparePaths(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * Resolve one document string to a collected file the way the
 * Rust plan's `resolve_resource` does: a reference containing
 * `/` is a path as-is; a bare reference tries
 * `resources/<ref>`, then `<ref>`, then the first path (in
 * bytewise order) ending `/<ref>`. Returns the chosen path,
 * or null when no candidate is collected.
 */
function resolveReference(
  reference: string,
  present: ReadonlySet<string>,
  sortedPaths: readonly string[],
): string | null {
  if (!reference) return null;
  if (reference.includes("/")) {
    return present.has(reference) ? reference : null;
  }
  const underResources = `resources/${reference}`;
  if (present.has(underResources)) return underResources;
  if (present.has(reference)) return reference;
  const suffix = `/${reference}`;
  return sortedPaths.find((p) => p.endsWith(suffix)) ?? null;
}

/**
 * Non-JSON files the Rust plan reads lazily while walking
 * dependencies: files referenced by string values in the
 * collected JSON documents. Unparseable JSON contributes no
 * references (Rust still records the file itself as an input;
 * the caller handles every `.json` path). The depth cap
 * mirrors serde_json's recursion limit for the same docs.
 */
function collectReferencedPaths(
  files: ReadonlyMap<string, Uint8Array>,
): Set<string> {
  const sortedPaths = [...files.keys()].sort(comparePaths);
  const present = new Set(sortedPaths);
  const found = new Set<string>();
  const visit = (value: unknown, depth: number): void => {
    if (depth > 128) return;
    if (typeof value === "string") {
      const hit = resolveReference(value, present, sortedPaths);
      if (hit !== null) found.add(hit);
      return;
    }
    if (Array.isArray(value)) {
      for (const item of value) visit(item, depth + 1);
      return;
    }
    if (value !== null && typeof value === "object") {
      for (const item of Object.values(value)) visit(item, depth + 1);
    }
  };
  for (const [path, bytes] of files) {
    if (!path.endsWith(".json")) continue;
    let doc: unknown;
    try {
      doc = JSON.parse(textDecoder.decode(bytes)) as unknown;
    } catch {
      continue;
    }
    visit(doc, 0);
  }
  return found;
}

/**
 * Dynamic-resource container keys (TASK-791): string payloads
 * under these keys are file references the Rust plan resolves
 * through `resolve_resource` (`resources/<ref>`, `<ref>`, then
 * a `/<ref>` suffix) and blocks on when missing. Mirrors the
 * Rust `DYNAMIC_RESOURCE_KEYS` + `collect_dynamic_refs` walk
 * exactly: objects recurse key by key; a matched key
 * contributes its string or string-array payload and is not
 * recursed into further (objects under a matched key recurse).
 */
const DYNAMIC_RESOURCE_KEYS: readonly string[] = [
  "assets",
  "resources",
  "files",
  "dynamic_resources",
];

function collectDynamicRefs(
  value: unknown,
  baseRef: string,
  out: { reference: string; originRef: string }[],
): void {
  if (Array.isArray(value)) {
    value.forEach((item, index) =>
      collectDynamicRefs(item, `${baseRef}[${index}]`, out),
    );
    return;
  }
  if (value === null || typeof value !== "object") return;
  for (const [key, inner] of Object.entries(value)) {
    const innerRef = baseRef ? `${baseRef}.${key}` : key;
    if (!DYNAMIC_RESOURCE_KEYS.includes(key)) {
      collectDynamicRefs(inner, innerRef, out);
      continue;
    }
    if (typeof inner === "string") {
      if (inner.length > 0) out.push({ reference: inner, originRef: innerRef });
    } else if (Array.isArray(inner)) {
      inner.forEach((item, index) => {
        if (typeof item === "string" && item.length > 0) {
          out.push({ reference: item, originRef: `${innerRef}[${index}]` });
        }
      });
    } else {
      collectDynamicRefs(inner, innerRef, out);
    }
  }
}

/**
 * Dependency diagnostics for the dynamic-resource channel
 * (TASK-791 AC1): every collected JSON document is walked the
 * Rust way; a reference that `resolveReference` cannot resolve
 * is a blocking `missing_dependency` diagnostic naming the
 * attempted first candidate (`resources/<ref>` for bare
 * references, the reference itself when it contains `/`).
 * Identical (path, reference, originRef) triples are reported
 * once, in bytewise path order.
 */
function dependencyDiagnostics(
  files: ReadonlyMap<string, Uint8Array>,
): BuildExportDiagnostic[] {
  const sortedPaths = [...files.keys()].sort(comparePaths);
  const present = new Set(sortedPaths);
  const diagnostics: BuildExportDiagnostic[] = [];
  const reported = new Set<string>();
  for (const path of sortedPaths) {
    if (!path.endsWith(".json")) continue;
    let doc: unknown;
    try {
      doc = JSON.parse(textDecoder.decode(files.get(path)!)) as unknown;
    } catch {
      continue;
    }
    const refs: { reference: string; originRef: string }[] = [];
    collectDynamicRefs(doc, "", refs);
    for (const { reference, originRef } of refs) {
      if (resolveReference(reference, present, sortedPaths) !== null) {
        continue;
      }
      const key = `${path}\n${reference}\n${originRef}`;
      if (reported.has(key)) continue;
      reported.add(key);
      const attempted = reference.includes("/")
        ? reference
        : `resources/${reference}`;
      diagnostics.push({
        code: "missing_dependency",
        message: `resource "${reference}" referenced from ${path} (${originRef}) does not exist in the project (attempted "${attempted}") — import the file into the project or fix the reference.`,
        originPath: path,
        originRef,
        blocking: true,
      });
    }
  }
  return diagnostics;
}

/**
 * Campaign manifest detection (TASK-791 AC1), mirroring the
 * Rust snapshot rule: the first root-level (no `/`) JSON
 * document, in bytewise path order, whose `levels` array
 * carries an entry with a string `id`.
 */
function detectCampaign(
  files: ReadonlyMap<string, Uint8Array>,
): BuildExportCampaignInfo | null {
  for (const path of [...files.keys()].sort(comparePaths)) {
    if (path.includes("/") || !path.endsWith(".json")) continue;
    let doc: unknown;
    try {
      doc = JSON.parse(textDecoder.decode(files.get(path)!)) as unknown;
    } catch {
      continue;
    }
    if (doc === null || typeof doc !== "object" || Array.isArray(doc)) {
      continue;
    }
    const levels = (doc as { levels?: unknown }).levels;
    if (!Array.isArray(levels)) continue;
    const levelIds = levels
      .map((level) =>
        level !== null &&
        typeof level === "object" &&
        !Array.isArray(level) &&
        typeof (level as { id?: unknown }).id === "string"
          ? ((level as { id: string }).id as string)
          : null,
      )
      .filter((id): id is string => id !== null && id.length > 0);
    if (levelIds.length > 0) {
      return { path, entryLevelId: levelIds[0], levelIds };
    }
  }
  return null;
}

/**
 * The one build fingerprint (TASK-641): SHA-256 of the
 * canonical JSON encoding of the playable-input map — compact
 * object, keys sorted bytewise, `path → sha256-hex`, exactly
 * `revision_of_json_value` over the Rust plan's `inputs`
 * (`doctor/game_plan.rs`). Playable inputs mirror the Rust
 * snapshot: every collected `.json` file (receipts/prefs are
 * already stripped by the collectors) plus referenced
 * non-JSON files. Unreferenced non-JSON files (README, host
 * export artifacts) are not inputs on either side.
 */
async function fingerprintOf(
  files: ReadonlyMap<string, Uint8Array>,
  hashes: ReadonlyMap<string, string>,
): Promise<string> {
  const inputs = new Map<string, string>();
  for (const [path, sha256] of hashes) {
    if (path.endsWith(".json")) inputs.set(path, sha256);
  }
  for (const path of collectReferencedPaths(files)) {
    const sha256 = hashes.get(path);
    if (sha256 !== undefined) inputs.set(path, sha256);
  }
  const canonical = `{${[...inputs.entries()]
    .sort(([a], [b]) => comparePaths(a, b))
    .map(
      ([path, sha256]) => `${JSON.stringify(path)}:${JSON.stringify(sha256)}`,
    )
    .join(",")}}`;
  return sha256Hex(textEncoder.encode(canonical));
}

/**
 * Remove stale transfer receipts from a collected file set
 * (TASK-618), recording each removal in `excluded` — the
 * external traceability record — instead of letting receipt
 * bytes enter the fingerprint, the plan or the package files.
 * Idempotent: an already-stripped set (or an exclusion already
 * recorded by `collectBackup`) passes through unchanged.
 */
function stripTransferReceipts(
  files: ReadonlyMap<string, Uint8Array>,
  excluded: readonly BackupExcluded[],
): { files: Map<string, Uint8Array>; excluded: BackupExcluded[] } {
  const nextFiles = new Map(files);
  const nextExcluded: BackupExcluded[] = [...excluded];
  for (const path of TRANSFER_RECEIPT_PATHS) {
    if (!nextFiles.delete(path)) continue;
    const reason =
      "transfer receipt, not project data (kept outside the playable package; recorded here as external traceability)";
    if (!nextExcluded.some((e) => e.path === path && e.reason === reason)) {
      nextExcluded.push({ path, reason });
    }
  }
  nextExcluded.sort((a, b) =>
    `${a.path ?? ""}${a.reason}`.localeCompare(`${b.path ?? ""}${b.reason}`),
  );
  return { files: nextFiles, excluded: nextExcluded };
}

/**
 * One full capture of a revision: the plan derived from it plus
 * the exact bytes/hashes it was derived from (TASK-606). A
 * caller that plans and then packages the SAME request passes
 * this snapshot to `buildBuildExportPackageFromSnapshot` instead
 * of letting the builder collect the source a second time. The
 * snapshot is single-request working state: never cache it
 * across requests or projects, and never mutate its maps — a
 * later request must capture its own revision afresh.
 */
export interface BuildExportSnapshot {
  readonly plan: BuildExportPlan;
  readonly files: ReadonlyMap<string, Uint8Array>;
  readonly hashes: ReadonlyMap<string, string>;
  readonly excluded: readonly {
    readonly path?: string;
    readonly reason: string;
  }[];
}

/**
 * Capture one revision and derive its plan from that capture:
 * ordered scenes with sizes and versions, the project icon, the
 * size estimate, the revision fingerprint, and navigable
 * diagnostics. Never writes anywhere.
 */
export async function captureBuildExportSnapshot(
  source: BuildExportSource,
  options: { readonly selectedStartPath?: string | null } = {},
): Promise<BuildExportSnapshot> {
  const rawCollected = await collectBackup(source);
  const collected = stripTransferReceipts(
    rawCollected.files,
    rawCollected.excluded,
  );
  const hashes = await hashesOf(collected.files);
  const plan = await buildPlanFromCollected(
    collected.files,
    hashes,
    options.selectedStartPath ?? null,
  );
  return {
    plan,
    files: collected.files,
    hashes,
    excluded: collected.excluded,
  };
}

/**
 * Read-only plan for the dialog. Equivalent to the plan half of
 * `captureBuildExportSnapshot`; callers that also package in the
 * same request should capture once and reuse the snapshot.
 */
export async function planBuildExport(
  source: BuildExportSource,
  options: { readonly selectedStartPath?: string | null } = {},
): Promise<BuildExportPlan> {
  return (await captureBuildExportSnapshot(source, options)).plan;
}

async function buildPlanFromCollected(
  files: ReadonlyMap<string, Uint8Array>,
  hashes: ReadonlyMap<string, string>,
  selectedStartPath: string | null,
): Promise<BuildExportPlan> {
  const project = parseProjectJson(files.get("project.json"));
  const projectName =
    typeof project?.name === "string" && project.name
      ? project.name
      : "Untitled project";
  const projectVersion =
    typeof project?.version === "string" && project.version
      ? project.version
      : typeof project?.version === "number"
        ? String(project.version)
        : "unknown";
  const { rows, start, resolution, diagnostics } = orderScenes(
    files,
    hashes,
    selectedStartPath,
  );
  const iconPath =
    [...files.keys()]
      .filter(isIconPath)
      .sort(
        (a, b) =>
          a.split("/").length - b.split("/").length || a.localeCompare(b),
      )[0] ?? null;
  const topLevel = new Set<string>();
  for (const path of files.keys()) {
    topLevel.add(path.split("/")[0]);
  }
  const estimateBytes = [...files.values()].reduce(
    (sum, b) => sum + b.length,
    0,
  );
  const fingerprint = await fingerprintOf(files, hashes);
  return {
    projectName,
    projectVersion,
    iconPath,
    campaign: detectCampaign(files),
    scenes: rows.map((c) => ({
      path: c.path,
      sceneId: c.sceneId,
      name: c.name,
      bytes: c.bytes,
      sha256: c.sha256,
      shortVersion: c.sha256.slice(0, 8),
      isStart: start !== null && c.path === start.path,
    })),
    startScenePath: start?.path ?? null,
    startResolution: resolution,
    estimateBytes,
    fileCount: files.size,
    fingerprint,
    topLevelEntries: [...topLevel].sort((a, b) => a.localeCompare(b)),
    // TASK-791: scene-order diagnostics first, then the
    // dynamic-resource dependency channel (both blocking sets
    // gate the dialog confirm and the package builder alike).
    diagnostics: [...diagnostics, ...dependencyDiagnostics(files)],
  };
}

// ── Destination / space / build-id validation ───────────────────────

export interface BuildExportValidation {
  readonly code: string;
  readonly message: string;
  readonly originPath: string | null;
  readonly blocking: boolean;
}

/**
 * Destination guard (AC3 "existing destination"): the native
 * build refuses an output that overlaps the project tree, so a
 * destination whose first segment already exists as a project
 * entry in this origin's storage is refused here first, with
 * the colliding entry named.
 */
export function validateBuildDestination(
  destination: string,
  topLevelEntries: readonly string[],
): BuildExportValidation | null {
  const dest = destination.trim();
  if (!dest) {
    return {
      code: "destination_empty",
      message:
        "Choose a destination folder for the build (for example dist/games/my-game).",
      originPath: null,
      blocking: true,
    };
  }
  if (dest.startsWith("/") || dest.startsWith("~")) {
    return {
      code: "destination_absolute",
      message: `Destination "${dest}" is absolute — use a path relative to the folder where you run the build command, so the package stays portable.`,
      originPath: null,
      blocking: true,
    };
  }
  const segments = dest.split("/").filter((s) => s.length > 0 && s !== ".");
  if (segments.some((s) => s === "..")) {
    return {
      code: "destination_escapes",
      message: `Destination "${dest}" contains ".." — choose a folder inside the working directory.`,
      originPath: null,
      blocking: true,
    };
  }
  const first = segments[0] ?? "";
  if (first && topLevelEntries.includes(first)) {
    return {
      code: "destination_exists",
      message: `Destination "${dest}" already exists in this project as "${first}" — the native build would overlap the project tree and refuse. Choose a new folder (for example dist/games/${slugifyProjectName("game")}).`,
      originPath: first,
      blocking: true,
    };
  }
  return null;
}

/**
 * Browser-side space guard (AC3 "insufficient space"): the page
 * cannot stat the host disk, but it can compare the estimated
 * package size against this origin's remaining storage quota —
 * the space the download itself needs here. The native command
 * rechecks the real destination on the host.
 */
export function validateStorageSpace(
  estimateBytes: number,
  quotaBytes: number | null,
  usageBytes: number | null,
): BuildExportValidation | null {
  if (quotaBytes === null || usageBytes === null || quotaBytes <= 0) {
    return null;
  }
  const free = quotaBytes - usageBytes;
  if (free < estimateBytes) {
    return {
      code: "insufficient_space",
      message: `Not enough browser storage in this origin for the ~${formatBytes(estimateBytes)} build package (about ${formatBytes(Math.max(0, free))} free). Free space in this origin or remove project files, then retry — nothing was downloaded.`,
      originPath: null,
      blocking: true,
    };
  }
  return null;
}

/**
 * Immutable build id accepted by `export --id` (TASK-582): the
 * BUILD-INFO SHA-256 (64 hex) or the plan fingerprint. Anything
 * with whitespace/quotes can never match and is refused here.
 */
export function validateBuildId(buildId: string): BuildExportValidation | null {
  const id = buildId.trim();
  if (!id) {
    return {
      code: "build_id_empty",
      message:
        "Paste the build id of the built folder you want to export: the SHA-256 of its BUILD-INFO.json bytes (run `sha256sum '<build folder>/BUILD-INFO.json'`) or the build_id printed in the native build receipt. BUILD-INFO.json holds no build_id property.",
      originPath: null,
      blocking: true,
    };
  }
  if (/[\s'"]/.test(id)) {
    return {
      code: "build_id_invalid",
      message: `Build id "${id}" contains spaces or quotes — copy the exact 64-character hex SHA-256 of the BUILD-INFO.json bytes (or the build_id from the native build receipt).`,
      originPath: null,
      blocking: true,
    };
  }
  if (/^[0-9a-fA-F]{64}$/.test(id) || /^[A-Za-z0-9_-]+$/.test(id)) {
    return null;
  }
  return {
    code: "build_id_invalid",
    message: `Build id "${id}" is neither a 64-hex BUILD-INFO SHA-256 nor a plan fingerprint (the plan_fingerprint property inside BUILD-INFO.json) — nothing will match it at export time; a wrong id there refuses and leaves any previous export untouched.`,
    originPath: null,
    blocking: true,
  };
}

// ── Exact native commands (TASK-580 build / TASK-582 export) ────────

export interface BuildExportCommands {
  readonly build: string;
  readonly buildRun: string;
  readonly openFolder: string;
}

function buildCommandLines(args: {
  destination: string;
  profile: string;
  target: string;
  startScenePath: string;
  run: boolean;
  packageSha256: string;
  /** Packed revision the host build is pinned to (TASK-791). */
  expectedRevision: string;
}): string {
  const runFlag = args.run ? " --run" : "";
  // TASK-791 (AC2/AC3): pin the packed revision so the host
  // rejects a stale checkout with `revision_conflict` instead
  // of assembling whatever the extracted folder became after
  // download. The fingerprint is hex; shellQuote keeps the
  // line copy-safe regardless.
  const pinFlag = ` --expected-revision ${shellQuote(args.expectedRevision)}`;
  return [
    `sha256sum ${BUILD_EXPORT_PACKAGE_NAME}   # must print ${args.packageSha256}`,
    `rm -rf ${BUILD_EXPORT_EXTRACT_DIR} && mkdir ${BUILD_EXPORT_EXTRACT_DIR} && unzip -o ${BUILD_EXPORT_PACKAGE_NAME} -d ${BUILD_EXPORT_EXTRACT_DIR}`,
    `./scripts/build-game.sh build --project-dir ${BUILD_EXPORT_EXTRACT_DIR} --out ${shellQuote(args.destination)} --profile ${shellQuote(args.profile)} --target ${shellQuote(args.target)} --start-scene ${shellQuote(args.startScenePath)}${pinFlag}${runFlag}`,
  ].join("\n");
}

/** Exact export command for one identified build (never rebuilds — TASK-582). */
export function buildExportCommand(args: {
  buildDir: string;
  outTar: string;
  buildId: string;
}): string {
  return [
    `./scripts/export-game.sh export --build-dir ${shellQuote(args.buildDir)} --out ${shellQuote(args.outTar)} --id ${shellQuote(args.buildId.trim())}`,
    `./scripts/export-game.sh verify --tar ${shellQuote(args.outTar)}`,
  ].join("\n");
}

// ── Package builder ─────────────────────────────────────────────────

export interface BuildExportManifest {
  readonly format: string;
  readonly version: number;
  readonly mode: BuildExportMode;
  readonly profile: string;
  readonly target: string;
  readonly destination: string;
  readonly projectName: string;
  readonly projectVersion: string;
  readonly iconPath: string | null;
  readonly startScenePath: string | null;
  readonly startResolution: string | null;
  readonly estimateBytes: number;
  readonly fingerprintBefore: string;
  readonly fingerprintAfter: string;
  readonly changedDuringBuild: boolean;
  readonly changedSinceOpened: boolean;
  readonly files: readonly BackupFileEntry[];
  readonly excluded: readonly {
    readonly path?: string;
    readonly reason: string;
  }[];
  readonly diagnostics: readonly BuildExportDiagnostic[];
}

export interface BuildExportPackage {
  readonly zipBytes: Uint8Array;
  readonly manifest: BuildExportManifest;
  readonly packageSha256: string;
  readonly plan: BuildExportPlan;
  readonly commands: BuildExportCommands;
  readonly downloadName: string;
  readonly destination: string;
  readonly profile: string;
  readonly target: string;
  readonly startScenePath: string | null;
  readonly changedDuringBuild: boolean;
  readonly changedSinceOpened: boolean;
}

export interface BuildBuildExportPackageOptions {
  readonly mode: BuildExportMode;
  readonly profile: string;
  readonly target: string;
  readonly destination: string;
  readonly startScenePath?: string | null;
  /** Fingerprint captured when the dialog opened (AC2 change warning). */
  readonly openedFingerprint?: string | null;
  readonly onPhase?: (
    phase: BuildExportPhase,
    phaseIndex: number,
  ) => void | Promise<void>;
  readonly isCancelled?: () => boolean;
  /** Test seam: awaited pause between phases so cancel/change are reachable. */
  readonly phaseDelayMs?: number;
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function hashesOf(
  files: ReadonlyMap<string, Uint8Array>,
): Promise<Map<string, string>> {
  const hashes = new Map<string, string>();
  for (const [path, bytes] of files) {
    hashes.set(path, await sha256Hex(bytes));
  }
  return hashes;
}

/**
 * Build the downloadable build package for one precise revision.
 * Phases run collect → order → hash → pack → verify; between
 * phases the cancel flag and the test delay are honoured. The
 * verify phase re-reads the source: if its fingerprint moved,
 * `changedDuringBuild` is set (the packaged bytes still record
 * the revision collected at the start — the divergence is
 * reported, never hidden). Reads only; never writes anywhere.
 */
type BuildPhaseGuard = (
  phase: BuildExportPhase,
  index: number,
) => Promise<void>;

function makePhaseGuard(
  options: BuildBuildExportPackageOptions,
): BuildPhaseGuard {
  const delay = options.phaseDelayMs ?? 0;
  return async (phase: BuildExportPhase, index: number) => {
    if (options.isCancelled?.()) throw new BuildExportCancelledError();
    await options.onPhase?.(phase, index);
    if (delay > 0) await sleep(delay);
    if (options.isCancelled?.()) throw new BuildExportCancelledError();
  };
}

export async function buildBuildExportPackage(
  source: BuildExportSource,
  options: BuildBuildExportPackageOptions,
): Promise<BuildExportPackage> {
  const guard = makePhaseGuard(options);

  await guard("collect", 0);
  const rawCollected = await collectBackup(source);
  const collected = stripTransferReceipts(
    rawCollected.files,
    rawCollected.excluded,
  );
  const hashesAtCollect = await hashesOf(collected.files);
  const fingerprintBefore = await fingerprintOf(
    collected.files,
    hashesAtCollect,
  );
  return buildPackageFromCollected(
    source,
    collected,
    hashesAtCollect,
    fingerprintBefore,
    options,
    guard,
  );
}

/**
 * Package an already-captured snapshot (TASK-606): the bytes are
 * packed exactly as captured — no second collect — while the
 * verify phase still re-reads `source` as the final drift check,
 * so a mid-build edit still lands in `changedDuringBuild` and
 * the delivered fingerprint pair stays honest. `source` is used
 * ONLY for that verify re-read. Guard `collect` still fires (for
 * progress/cancel parity) but reads nothing.
 */
export async function buildBuildExportPackageFromSnapshot(
  source: BuildExportSource,
  snapshot: BuildExportSnapshot,
  options: BuildBuildExportPackageOptions,
): Promise<BuildExportPackage> {
  const guard = makePhaseGuard(options);

  await guard("collect", 0);
  const fingerprintBefore = await fingerprintOf(
    snapshot.files,
    snapshot.hashes,
  );
  return buildPackageFromCollected(
    source,
    { files: snapshot.files, excluded: snapshot.excluded },
    snapshot.hashes,
    fingerprintBefore,
    options,
    guard,
  );
}

async function buildPackageFromCollected(
  source: BuildExportSource,
  collected: {
    readonly files: ReadonlyMap<string, Uint8Array>;
    readonly excluded: readonly {
      readonly path?: string;
      readonly reason: string;
    }[];
  },
  hashesAtCollect: ReadonlyMap<string, string>,
  fingerprintBefore: string,
  options: BuildBuildExportPackageOptions,
  guard: BuildPhaseGuard,
): Promise<BuildExportPackage> {
  // TASK-618 choke point: strip stale receipts even from a
  // hand-built snapshot, and keep hashes/fingerprint aligned
  // with the stripped file set. Capture/collect already strip,
  // so this is normally a no-op.
  const stripped = stripTransferReceipts(collected.files, collected.excluded);
  const effectiveFiles = stripped.files;
  const effectiveHashes = new Map(
    [...hashesAtCollect].filter(([path]) => effectiveFiles.has(path)),
  );
  const effectiveFingerprintBefore =
    effectiveHashes.size === hashesAtCollect.size
      ? fingerprintBefore
      : await fingerprintOf(effectiveFiles, effectiveHashes);
  await guard("order", 1);
  const plan = await buildPlanFromCollected(
    effectiveFiles,
    effectiveHashes,
    options.startScenePath ?? null,
  );
  const blocking = plan.diagnostics.filter((d) => d.blocking);
  if (blocking.length > 0) {
    throw new BuildExportHandoffError(
      `Cannot build yet: ${blocking.map((d) => d.message).join(" ")}`,
    );
  }
  const destProblem = validateBuildDestination(
    options.destination,
    plan.topLevelEntries,
  );
  if (destProblem?.blocking) {
    throw new BuildExportHandoffError(destProblem.message);
  }

  await guard("hash", 2);
  const entries: BackupFileEntry[] = [];
  for (const path of [...effectiveFiles.keys()].sort((a, b) =>
    a.localeCompare(b),
  )) {
    entries.push({
      path,
      bytes: effectiveFiles.get(path)!.length,
      sha256: effectiveHashes.get(path)!,
    });
  }

  await guard("pack", 3);
  const startScenePath = plan.startScenePath;
  const manifestBase: Omit<
    BuildExportManifest,
    "fingerprintAfter" | "changedDuringBuild" | "changedSinceOpened"
  > = {
    format: BUILD_EXPORT_FORMAT,
    version: BUILD_EXPORT_VERSION,
    mode: options.mode,
    profile: options.profile,
    target: options.target,
    destination: options.destination,
    projectName: plan.projectName,
    projectVersion: plan.projectVersion,
    iconPath: plan.iconPath,
    startScenePath,
    startResolution: plan.startResolution,
    estimateBytes: plan.estimateBytes,
    fingerprintBefore: effectiveFingerprintBefore,
    files: entries,
    excluded: stripped.excluded,
    diagnostics: plan.diagnostics,
  };
  await guard("verify", 4);
  const rawRecollected = await collectBackup(source);
  const recollected = stripTransferReceipts(
    rawRecollected.files,
    rawRecollected.excluded,
  );
  const hashesAfter = await hashesOf(recollected.files);
  const fingerprintAfter = await fingerprintOf(recollected.files, hashesAfter);
  const changedDuringBuild = fingerprintAfter !== effectiveFingerprintBefore;
  const changedSinceOpened = Boolean(
    options.openedFingerprint &&
    options.openedFingerprint !== effectiveFingerprintBefore,
  );

  const manifest: BuildExportManifest = {
    ...manifestBase,
    fingerprintAfter,
    changedDuringBuild,
    changedSinceOpened,
  };
  // The manifest inside the zip carries the final verdicts
  // (deterministic: same revision + same verdicts ⇒ same bytes).
  const finalManifestBytes = textEncoder.encode(
    `${JSON.stringify(manifest, null, 2)}\n`,
  );
  const finalZipBytes = buildDeterministicZip(
    [...entries.map((e) => e.path), BUILD_EXPORT_MANIFEST_PATH]
      .sort((a, b) => a.localeCompare(b))
      .map((path) => ({
        path,
        data:
          path === BUILD_EXPORT_MANIFEST_PATH
            ? finalManifestBytes
            : effectiveFiles.get(path)!,
      })),
  );
  const finalPackageSha256 = await sha256Hex(finalZipBytes);

  const destination = options.destination.trim();
  const commands: BuildExportCommands = {
    build: buildCommandLines({
      destination,
      profile: options.profile,
      target: options.target,
      startScenePath: startScenePath ?? "",
      run: false,
      packageSha256: finalPackageSha256,
      expectedRevision: plan.fingerprint,
    }),
    buildRun: buildCommandLines({
      destination,
      profile: options.profile,
      target: options.target,
      startScenePath: startScenePath ?? "",
      run: true,
      packageSha256: finalPackageSha256,
      expectedRevision: plan.fingerprint,
    }),
    openFolder: `xdg-open ${shellQuote(destination)}`,
  };

  return {
    zipBytes: finalZipBytes,
    manifest,
    packageSha256: finalPackageSha256,
    plan,
    commands,
    downloadName: BUILD_EXPORT_PACKAGE_NAME,
    destination,
    profile: options.profile,
    target: options.target,
    startScenePath,
    changedDuringBuild,
    changedSinceOpened,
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
    throw new BuildExportHandoffError(
      "OPFS bridges are not available in this browser (Origin Private File System required) — no plan or package was built.",
    );
  }
  return w;
}

function opfsSource(): BuildExportSource {
  const bridges = opfsReadBridges();
  return {
    listTree: () => listOpfsProjectFiles(),
    loadBinary: async (path) => {
      const result = await bridges.opfs_load_binary(path);
      if (!result.ok || !result.value) {
        throw new BuildExportHandoffError(
          `Could not read "${path}" from this origin's storage: ${result.error ?? "unknown error"}`,
        );
      }
      return result.value;
    },
  };
}

/**
 * The production OPFS source as a reusable seam (TASK-606): one
 * `prepare` capture + verify re-read share this single object.
 */
export function buildExportSourceFromOpfs(): BuildExportSource {
  return opfsSource();
}

/** Live read-only plan from this origin's OPFS project. */
export async function planBuildExportFromOpfs(): Promise<BuildExportPlan> {
  return planBuildExport(opfsSource());
}

/** Build the package from this origin's OPFS project (read-only). */
export async function buildBuildExportPackageFromOpfs(
  options: BuildBuildExportPackageOptions,
): Promise<BuildExportPackage> {
  return buildBuildExportPackage(opfsSource(), options);
}

/** Trigger the browser download of a built package. */
export function downloadBuildExportPackage(pkg: BuildExportPackage): void {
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

// ── GUI dialog state machine ────────────────────────────────────────

export interface BuildExportConfirmArgs {
  readonly profile: string;
  readonly target: string;
  readonly destination: string;
  readonly startScenePath: string | null;
}

/**
 * The pending native-assembly request (TASK-791 AC3): what the
 * browser asks a linked host to run, shown while no host is
 * linked. Structured on purpose — the dialog renders it
 * verbatim, so "no host" is a visible pending request with a
 * checkable identity, never a simulated success.
 * `executed`/`nativeBuildExecuted` are always false here: this
 * page assembled no native folder.
 */
export interface BuildExportPendingHostRequest {
  /** Browser operation id tracking this preparation (AC1). */
  readonly operationId: string;
  readonly status: "pending_host";
  readonly executed: false;
  readonly nativeBuildExecuted: false;
  /** Plan fingerprint of the packed revision (host pin). */
  readonly revision: string;
  readonly destination: string;
  readonly profile: string;
  readonly target: string;
  readonly startScenePath: string | null;
  /** Package SHA-256 once packed; null while preparing. */
  readonly packageSha256: string | null;
}

export function buildExportPendingHostRequest(args: {
  operationId: string;
  revision: string;
  destination: string;
  profile: string;
  target: string;
  startScenePath: string | null;
  packageSha256: string | null;
}): BuildExportPendingHostRequest {
  return {
    operationId: args.operationId,
    status: "pending_host",
    executed: false,
    nativeBuildExecuted: false,
    revision: args.revision,
    destination: args.destination,
    profile: args.profile,
    target: args.target,
    startScenePath: args.startScenePath,
    packageSha256: args.packageSha256,
  };
}

/** Everything the GUI shows after a package was downloaded. */
export interface BuildExportResultInfo {
  /**
   * Browser operation id of the preparation that produced this
   * package (TASK-791 AC1 tracking); null only for results
   * built outside the dialog controller.
   */
  readonly operationId: string | null;
  readonly mode: BuildExportMode;
  readonly profile: string;
  readonly target: string;
  readonly destination: string;
  readonly projectName: string;
  readonly projectVersion: string;
  readonly iconPath: string | null;
  readonly startScenePath: string | null;
  readonly startResolution: string | null;
  readonly fileCount: number;
  readonly estimateBytes: number;
  readonly fingerprintBefore: string;
  readonly fingerprintAfter: string;
  readonly changedDuringBuild: boolean;
  readonly changedSinceOpened: boolean;
  readonly packageSha256: string;
  readonly downloadName: string;
  readonly commands: BuildExportCommands;
}

export function buildExportResultInfo(
  pkg: BuildExportPackage,
  operationId: string | null = null,
): BuildExportResultInfo {
  return {
    operationId,
    mode: pkg.manifest.mode,
    profile: pkg.profile,
    target: pkg.target,
    destination: pkg.destination,
    projectName: pkg.manifest.projectName,
    projectVersion: pkg.manifest.projectVersion,
    iconPath: pkg.manifest.iconPath,
    startScenePath: pkg.startScenePath,
    startResolution: pkg.manifest.startResolution,
    fileCount: pkg.manifest.files.length,
    estimateBytes: pkg.manifest.estimateBytes,
    fingerprintBefore: pkg.manifest.fingerprintBefore,
    fingerprintAfter: pkg.manifest.fingerprintAfter,
    changedDuringBuild: pkg.changedDuringBuild,
    changedSinceOpened: pkg.changedSinceOpened,
    packageSha256: pkg.packageSha256,
    downloadName: pkg.downloadName,
    commands: pkg.commands,
  };
}

/** GUI dialog state machine for Build Game / Export Game. */
export type BuildExportDialogState =
  | { readonly kind: "closed" }
  | {
      readonly kind: "choose";
      readonly mode: BuildExportMode;
      readonly plan: BuildExportPlan;
    }
  | {
      readonly kind: "working";
      readonly mode: BuildExportMode;
      readonly phase: BuildExportPhase;
      readonly phaseIndex: number;
      readonly args: BuildExportConfirmArgs;
      /** Preparation operation id visible for the whole flight (TASK-791 AC1). */
      readonly operationId: string;
    }
  | { readonly kind: "done"; readonly result: BuildExportResultInfo }
  | {
      readonly kind: "error";
      readonly mode: BuildExportMode;
      readonly message: string;
      readonly args: BuildExportConfirmArgs | null;
      /** Failed flight's operation id, when the failure came from a confirm (TASK-791). */
      readonly operationId: string | null;
      /**
       * Last successful package of this controller, preserved
       * across a later failure (TASK-791 AC3): the failed
       * attempt downloaded nothing new, and its reference stays
       * visible instead of being overwritten by the error.
       */
      readonly previousResult: BuildExportResultInfo | null;
    };
