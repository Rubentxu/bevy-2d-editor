import { callBridge, bridgeReady } from "./bridge-call";
// ─────────────────────────────────────────────────────────────────────────────
// Validation Center — unified project-wide issue surfacing
// Phase B: compose all issue classes per spec §3 `validation-center`
// ─────────────────────────────────────────────────────────────────────────────

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

/**
 * Unified validation issue surfaced by the Validation Center.
 * Aggregates all issue classes per spec §3 `validation-center`:
 * - catalog warnings         → domain: "asset"
 * - export warnings         → domain: "asset"
 * - logic validation issues → domain: "logic"
 * - override resync reports → domain: "scene"
 * - dirty-scene issues      → domain: "scene"
 * - schema authoring issues → domain: "code"
 * - AI proposal failures    → domain: "ai"
 *
 * The `domain` field mirrors the spec's grouping dimension
 * (scene / asset / logic / code / runtime / ai).
 */
export interface ValidationIssue {
  id: string;
  /** "error" | "warning" | "info" */
  severity: "error" | "warning" | "info";
  /** Granular category as reported by the source. */
  category:
    "catalog" | "override" | "export" | "schema" | "dirty" | "logic" | "ai";
  /** Spec grouping dimension (scene / asset / logic / code / runtime / ai). */
  domain: "scene" | "asset" | "logic" | "code" | "runtime" | "ai";
  /** Machine-readable issue code (e.g. "orphaned_index", "missing_entity"). */
  code: string;
  /** Human-readable description. */
  message: string;
  /** StableId of the affected entity, if applicable. */
  affected_entity_id?: string;
  /** asset_id of the affected asset, if applicable. */
  affected_asset_id?: string;
  /** scene_id of the affected scene, if applicable. */
  affected_scene_id?: string;
  /** Component type_id of the affected field, if applicable (TASK-31 AC3). */
  affected_component_type_id?: string;
  /** Dotted field path of the affected field, e.g. "translation.x" (TASK-31 AC3). */
  affected_field_path?: string;
}

/**
 * Custom DOM event dispatched by the Validation Center when the user asks
 * to navigate to an issue. The Inspector listens for it and focuses the
 * affected field in the already-mounted panel instead of rebuilding a
 * second inspector (TASK-31 AC3).
 */
export const VALIDATION_NAVIGATE_EVENT = "bevy:validation-navigate";

export interface ValidationNavigateDetail {
  entityId?: string;
  typeId?: string;
  fieldPath?: string;
}

/**
 * Custom DOM event dispatched by surfaces that list validation issues
 * (e.g. ProblemsTab, TASK-343) when the user asks to open one issue's
 * detail. The Validation Center listens while mounted and selects the
 * issue by its stable `id`; when it is closed, the opening bridge call
 * (`__navigateToValidationIssue`) records the same id on
 * `window.__focusedValidationIssueId`, which the center reads on mount.
 */
export const VALIDATION_FOCUS_EVENT = "bevy:validation-focus-issue";

export interface ValidationFocusDetail {
  issueId: string;
  /**
   * The issue snapshot from the requesting surface. Carried because
   * schema/AI registry issues drain on first fetch: after ProblemsTab
   * consumed one, the Validation Center's own fetch cannot see it
   * again, so the detail pane falls back to this snapshot while the
   * re-fetchable sources (WASM, sprite, override, dirty) resolve by id
   * against the center's list.
   */
  issue?: ValidationIssue;
}

/**
 * Last focus request, kept at module scope so it survives the center
 * being closed: an event dispatched before the center mounts would be
 * lost, but the mount-time read (`peekValidationFocus`) still finds it.
 */
let _pendingFocus: ValidationFocusDetail | null = null;

/** Ask the Validation Center to focus `issue` (no-op when it is closed). */
export function requestValidationFocus(issue: ValidationIssue): void {
  const detail: ValidationFocusDetail = { issueId: issue.id, issue };
  _pendingFocus = detail;
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent(VALIDATION_FOCUS_EVENT, { detail }));
}

/** The pending focus request, if any (read on Validation Center mount/fetch). */
export function peekValidationFocus(): ValidationFocusDetail | null {
  return _pendingFocus;
}

/** Clear the pending focus request once the center has applied it. */
export function consumeValidationFocus(issueId: string): void {
  if (_pendingFocus?.issueId === issueId) _pendingFocus = null;
}

/** Maps granular category → spec domain grouping. */
function categoryToDomain(
  category: ValidationIssue["category"],
): ValidationIssue["domain"] {
  switch (category) {
    case "catalog":
    case "export":
      return "asset";
    case "override":
    case "dirty":
      return "scene";
    case "logic":
      return "logic";
    case "schema":
      return "code";
    case "ai":
      return "ai";
    default:
      return "runtime";
  }
}

// ── WASM issues (catalog + export + logic) ───────────────────────────────────

interface WasmValidationIssue {
  id: string;
  severity: "error" | "warning" | "info";
  category: string;
  code: string;
  message: string;
  affected_entity_id?: string;
  affected_asset_id?: string;
  affected_scene_id?: string;
  affected_component_type_id?: string;
  affected_field_path?: string;
}

/**
 * Get all validation issues from Rust/WASM: catalog warnings, export warnings,
 * and logic validation issues.
 */
async function getWasmIssues(): Promise<ValidationIssue[]> {
  try {
    await waitForEngine();
  } catch {
    return [];
  }
  const raw = await callBridge("get_validation_issues_wasm");
  const parsed: WasmValidationIssue[] =
    typeof raw === "string" ? JSON.parse(raw) : raw;
  return parsed.map((iss) => ({
    ...iss,
    category: iss.category as ValidationIssue["category"],
    domain: categoryToDomain(iss.category as ValidationIssue["category"]),
  }));
}

// ── Override resync reports ────────────────────────────────────────────────────

/**
 * Resync report shape returned by the WASM `get_resync_reports` bridge.
 * Mirrors the Rust `ResyncReport` struct.
 */
export interface ResyncReport {
  active: number;
  orphaned: number;
  stale: number;
  conflict: number;
  rebound: number;
}

async function getOverrideResyncIssues(): Promise<ValidationIssue[]> {
  try {
    await waitForEngine();
  } catch {
    return [];
  }
  const result = await callBridge("get_resync_reports");
  const reports: Array<[string, ResyncReport]> =
    typeof result === "string" ? JSON.parse(result) : result;
  const issues: ValidationIssue[] = [];

  for (const [instanceId, report] of reports) {
    if (report.stale > 0) {
      issues.push({
        id: `override-stale-${instanceId}`,
        severity: "warning",
        category: "override",
        domain: "scene",
        code: "stale_overrides",
        message: `${report.stale} stale override${report.stale !== 1 ? "s" : ""} for instance ${instanceId}`,
        affected_entity_id: undefined,
        affected_asset_id: undefined,
        affected_scene_id: undefined,
      });
    }
    if (report.conflict > 0) {
      issues.push({
        id: `override-conflict-${instanceId}`,
        severity: "error",
        category: "override",
        domain: "scene",
        code: "conflict_overrides",
        message: `${report.conflict} conflicting override${report.conflict !== 1 ? "s" : ""} for instance ${instanceId}`,
        affected_entity_id: undefined,
        affected_asset_id: undefined,
        affected_scene_id: undefined,
      });
    }
    if (report.orphaned > 0) {
      issues.push({
        id: `override-orphaned-${instanceId}`,
        severity: "error",
        category: "override",
        domain: "scene",
        code: "orphaned_overrides",
        message: `${report.orphaned} orphaned override${report.orphaned !== 1 ? "s" : ""} for instance ${instanceId}`,
        affected_entity_id: undefined,
        affected_asset_id: undefined,
        affected_scene_id: undefined,
      });
    }
  }

  return issues;
}

// ── Dirty-scene issues ────────────────────────────────────────────────────────

interface SceneInfo {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
}

async function listScenesExtended(): Promise<SceneInfo[]> {
  try {
    await waitForEngine();
  } catch {
    return [];
  }
  const result = await callBridge("list_scenes_extended");
  return typeof result === "string" ? JSON.parse(result) : result;
}

async function getDirtySceneIssues(): Promise<ValidationIssue[]> {
  try {
    const scenes = await listScenesExtended();
    return scenes
      .filter((s) => s.is_dirty)
      .map((s): ValidationIssue => ({
        id: `dirty-scene-${s.id}`,
        severity: "info",
        category: "dirty",
        domain: "scene",
        code: "dirty_scene",
        message: `Scene "${s.name}" has unsaved changes`,
        affected_scene_id: s.id,
      }));
  } catch {
    return [];
  }
}

// ── Schema authoring issues ────────────────────────────────────────────────────

/**
 * Module-level registry for schema authoring issues.
 * Components (e.g. SchemaAuthoringPanel) call registerSchemaIssue() to
 * record issues; getSchemaIssues() clears the consumed batch and returns it.
 * This is a fire-and-forget channel — issues are owned by the Validation Center.
 */
const _schemaIssues: ValidationIssue[] = [];

export function registerSchemaIssue(issue: Omit<ValidationIssue, "id">): void {
  _schemaIssues.push({
    ...issue,
    id: `schema-${Date.now()}-${Math.random().toString(36).slice(2)}`,
  });
}

function getSchemaIssues(): ValidationIssue[] {
  const consumed = [..._schemaIssues];
  _schemaIssues.length = 0;
  return consumed;
}

// ── AI proposal/apply failures ─────────────────────────────────────────────────

/**
 * Module-level registry for AI proposal and apply failures.
 * useAIAssistant calls recordAIProposalFailure() when a proposal fails to apply
 * or when the AI proxy returns an error. getAIProposalFailures() clears the
 * batch and returns it for aggregation.
 */
const _aiFailures: ValidationIssue[] = [];

export function recordAIProposalFailure(failure: {
  code: string;
  message: string;
  affected_asset_id?: string;
  affected_scene_id?: string;
}): void {
  _aiFailures.push({
    id: `ai-failure-${Date.now()}-${Math.random().toString(36).slice(2)}`,
    severity: "error",
    category: "ai",
    domain: "ai",
    code: failure.code,
    message: failure.message,
    affected_asset_id: failure.affected_asset_id,
    affected_scene_id: failure.affected_scene_id,
  });
}

function getAIProposalFailures(): ValidationIssue[] {
  const consumed = [..._aiFailures];
  _aiFailures.length = 0;
  return consumed;
}

// ── Sprite diagnostics (TASK-84 AC3) ──────────────────────────────────────────

/**
 * Discriminated result of decoding one diagnostics bridge payload
 * (TASK-675): a corrupt payload (`invalid`) is never again
 * indistinguishable from a valid empty list (`available` with no
 * items), and a missing getter/payload (`absent`) is distinct from
 * both. Holders of a previous observation keep it on
 * `invalid`/`absent`; only `available` may replace it — including
 * retiring alerts after a valid empty list.
 */
export type DiagnosticListResult =
  | { status: "available"; items: Record<string, unknown>[] }
  | { status: "invalid"; error: string }
  | { status: "absent"; error: string };

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Shared decoder for diagnostics bridge payloads (JSON string or
 * already-parsed), used by both this service and `useProblems`
 * (TASK-675). A present-but-unparseable or non-array payload is
 * `invalid`; a null/undefined payload is `absent`; an array is
 * `available` (non-object entries dropped, as before).
 */
export function decodeDiagnosticList(raw: unknown): DiagnosticListResult {
  if (raw === null || raw === undefined) {
    return { status: "absent", error: "diagnostic payload absent" };
  }
  let parsed: unknown;
  if (typeof raw === "string") {
    try {
      parsed = JSON.parse(raw);
    } catch (error) {
      return {
        status: "invalid",
        error: `invalid diagnostic payload: ${errorText(error)}`,
      };
    }
  } else {
    parsed = raw;
  }
  if (!Array.isArray(parsed)) {
    return {
      status: "invalid",
      error: "invalid diagnostic payload: expected an array",
    };
  }
  return {
    status: "available",
    items: parsed.filter((d) => typeof d === "object" && d !== null) as Record<
      string,
      unknown
    >[],
  };
}

type SpriteDiagnosticGetter =
  | "get_sprite_image_diagnostics"
  | "get_sprite_material_diagnostics"
  | "get_texture_profile_diagnostics";

async function fetchDiagnosticList(
  name: SpriteDiagnosticGetter,
): Promise<DiagnosticListResult> {
  let raw: unknown;
  try {
    raw = await callBridge(name);
  } catch (error) {
    return {
      status: "absent",
      error: `${name} unavailable: ${errorText(error)}`,
    };
  }
  const decoded = decodeDiagnosticList(raw);
  if (decoded.status === "available") return decoded;
  return { status: decoded.status, error: `${name}: ${decoded.error}` };
}

/** Discriminated sprite-diagnostics observation (TASK-675). */
export type SpriteIssuesResult =
  | { status: "available"; issues: ValidationIssue[] }
  | { status: "invalid"; error: string }
  | { status: "absent"; error: string };

/**
 * TASK-84 AC3: mirror the Sprite2D bridge diagnostics as validation
 * issues — the same mapping ProblemsTab (TASK-68) builds from the same
 * three getters, so the Validation Center and ProblemsTab counts agree.
 * Applied texture profiles are healthy state, not problems, and are
 * skipped. Shared by the aggregator and the `useProblems` sprite poll
 * (TASK-675) so the two surfaces cannot drift apart.
 */
export function mapSpriteDiagnostics(
  images: Record<string, unknown>[],
  materials: Record<string, unknown>[],
  textures: Record<string, unknown>[],
): ValidationIssue[] {
  const issues: ValidationIssue[] = [];
  for (const d of images) {
    const asset = String(d.asset ?? "");
    if (!asset) continue;
    issues.push({
      id: `sprite-image-${asset}`,
      severity: "error",
      category: "catalog",
      domain: "asset",
      code: "sprite_image_not_found",
      message: `Sprite image "${asset}" not found — showing magenta fallback. ${String(d.error ?? "")}`,
      affected_asset_id: asset,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "asset",
    });
  }
  for (const d of materials) {
    const entity = String(d.entity ?? "");
    const preset = String(d.preset ?? "");
    const entityId = entity.startsWith("entity ")
      ? entity.slice("entity ".length)
      : entity;
    issues.push({
      id: `sprite-material-${entity}-${preset}`,
      severity: "warning",
      category: "catalog",
      domain: "scene",
      code: "sprite_material_not_applied",
      message: `Material preset "${preset}" not applied: ${String(d.error ?? "")}`,
      affected_entity_id: entityId || undefined,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "material_preset",
    });
  }
  for (const d of textures) {
    if (d.applied === true) continue;
    const asset = String(d.asset ?? "");
    const profileName = String(d.profile ?? "");
    const reason = String(d.reason ?? "");
    if (!asset) continue;
    const detail =
      reason === "source_changed"
        ? "source changed since the profile was recorded — showing original with default sampling"
        : reason === "derived_missing"
          ? "derived asset missing — showing original with default sampling"
          : "showing original with default sampling";
    issues.push({
      id: `texture-profile-${asset}-${reason}`,
      severity: "warning",
      category: "catalog",
      domain: "asset",
      code: `texture_profile_${reason}`,
      message: `Texture profile ${profileName} not applied (${reason}): ${detail}.`,
      affected_asset_id: asset,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "asset",
    });
  }
  return issues;
}

/**
 * Fetch the three sprite-diagnostics getters once and decode them with
 * the shared decoder (TASK-675). The first non-`available` getter (in
 * image → material → texture order) decides the result: `invalid`
 * when its payload is present but corrupt, `absent` when the getter
 * or engine is unavailable. Never throws.
 */
export async function fetchSpriteIssues(): Promise<SpriteIssuesResult> {
  try {
    await waitForEngine();
  } catch (error) {
    return {
      status: "absent",
      error: `engine not ready: ${errorText(error)}`,
    };
  }
  const [images, materials, textures] = await Promise.all([
    fetchDiagnosticList("get_sprite_image_diagnostics"),
    fetchDiagnosticList("get_sprite_material_diagnostics"),
    fetchDiagnosticList("get_texture_profile_diagnostics"),
  ]);
  if (images.status !== "available") return images;
  if (materials.status !== "available") return materials;
  if (textures.status !== "available") return textures;
  return {
    status: "available",
    issues: mapSpriteDiagnostics(images.items, materials.items, textures.items),
  };
}

// ── Public API ────────────────────────────────────────────────────────────────

/**
 * Compose all issue classes into a single flat list, sorted by severity
 * (errors first, then warnings, then info) and grouped by domain in the UI.
 *
 * Issue classes aggregated:
 * 1. WASM validation issues  — catalog, export, logic (from get_validation_issues_wasm)
 * 2. Override resync reports — stale / conflict / orphaned (from get_resync_reports)
 * 3. Dirty-scene issues      — (from list_scenes_extended is_dirty flag)
 * 4. Schema authoring issues  — (from registerSchemaIssue channel)
 * 5. AI proposal failures    — (from recordAIProposalFailure channel)
 * 6. Sprite diagnostics      — image / material / texture (TASK-68 getters,
 *    same mapping ProblemsTab mirrors — TASK-84 AC3)
 *
 * `getAllValidationIssues` keeps the TASK-343 contract: it throws when
 * the primary WASM validation bridge fails, so callers render an error
 * state instead of a false "healthy" empty list.
 */
/**
 * Discriminated result of one full validation aggregation (TASK-675).
 * `available` carries the non-sprite issues plus the sprite slice's
 * own discriminated result from the same single fetch, so a sprite
 * failure never masquerades as a valid empty sprite list.
 * `invalid` = a present payload could not be decoded;
 * `absent` = the primary getter is unavailable. Never throws.
 */
export type ValidationIssuesResult =
  | {
      status: "available";
      /** Aggregated non-sprite issues (WASM, override, dirty, schema, AI). */
      issues: ValidationIssue[];
      /** Sprite slice of the same fetch, discriminated on its own. */
      sprite: SpriteIssuesResult;
      /** When this observation was taken (epoch ms). */
      observedAt: number;
    }
  | { status: "invalid"; error: string }
  | { status: "absent"; error: string };

/** Dedupe by id (last wins) and sort errors → warnings → info, then domain, then code. */
function dedupeAndSortIssues(issues: ValidationIssue[]): ValidationIssue[] {
  const byId = new Map<string, ValidationIssue>();
  for (const issue of issues) {
    byId.set(issue.id, issue);
  }
  const all = [...byId.values()];
  const severityRank = { error: 0, warning: 1, info: 2 } as const;
  all.sort((a, b) => {
    if (severityRank[a.severity] !== severityRank[b.severity]) {
      return severityRank[a.severity] - severityRank[b.severity];
    }
    if (a.domain !== b.domain) return a.domain.localeCompare(b.domain);
    return a.code.localeCompare(b.code);
  });
  return all;
}

/**
 * One discriminated aggregation pass (TASK-675): the current unified
 * aggregator (`getAllValidationIssues`) with its sprite slice exposed
 * instead of silently flattened to []. The schema/AI queues are
 * drained only after the WASM source succeeds, so a failed load
 * never loses registered issues. Never throws.
 */
export async function getAllValidationIssuesResult(): Promise<ValidationIssuesResult> {
  let wasmIssues: ValidationIssue[];
  try {
    wasmIssues = await getWasmIssues();
  } catch (error) {
    const message = errorText(error);
    return message.includes("export not available")
      ? { status: "absent", error: message }
      : { status: "invalid", error: message };
  }
  try {
    const [overrideIssues, dirtyIssues, schemaIssues, aiFailures, sprite] =
      await Promise.all([
        getOverrideResyncIssues().catch(() => []),
        getDirtySceneIssues().catch(() => []),
        Promise.resolve(getSchemaIssues()),
        Promise.resolve(getAIProposalFailures()),
        fetchSpriteIssues(),
      ]);
    return {
      status: "available",
      issues: dedupeAndSortIssues([
        ...wasmIssues,
        ...overrideIssues,
        ...dirtyIssues,
        ...schemaIssues,
        ...aiFailures,
      ]),
      sprite,
      observedAt: Date.now(),
    };
  } catch (error) {
    return { status: "invalid", error: errorText(error) };
  }
}

export async function getAllValidationIssues(): Promise<ValidationIssue[]> {
  const result = await getAllValidationIssuesResult();
  if (result.status !== "available") {
    // TASK-343: the primary failure propagates so callers render an
    // error state instead of a false "healthy" empty list.
    throw new Error(result.error);
  }
  // Secondary mirrors stay lenient here ([]): a sprite failure only
  // drops the sprite slice from this legacy flat list, while the
  // discriminated result above surfaces it to `useProblems`.
  const spriteIssues =
    result.sprite.status === "available" ? result.sprite.issues : [];
  return dedupeAndSortIssues([...result.issues, ...spriteIssues]);
}

/**
 * Backwards-compatible alias — existing callers that imported getValidationIssues
 * from this module continue to work without changes.
 * @deprecated Use getAllValidationIssues() for the unified aggregation, or
 * getAllValidationIssuesResult() for the discriminated observation (TASK-675).
 */
export async function getValidationIssues(): Promise<ValidationIssue[]> {
  return getAllValidationIssues();
}

// ── Test helpers (Playwright seed support) ──────────────────────────────────────

/** Expose registration functions on window for Playwright test seeding. */
if (typeof window !== "undefined") {
  (window as any).__registerSchemaIssue = registerSchemaIssue;
  (window as any).__recordAIProposalFailure = recordAIProposalFailure;
}
