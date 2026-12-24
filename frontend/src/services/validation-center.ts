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
  const result = await callBridge<SceneInfo[]>("list_scenes_extended");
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

/** Parse a diagnostics bridge payload (JSON string or already-parsed). */
function parseDiagnosticList(raw: unknown): Record<string, unknown>[] {
  try {
    const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(parsed)
      ? (parsed.filter((d) => typeof d === "object" && d !== null) as Record<
          string,
          unknown
        >[])
      : [];
  } catch {
    return [];
  }
}

async function fetchDiagnosticList(
  name:
    | "get_sprite_image_diagnostics"
    | "get_sprite_material_diagnostics"
    | "get_texture_profile_diagnostics",
): Promise<Record<string, unknown>[] | null> {
  try {
    const raw = await callBridge(name);
    return parseDiagnosticList(raw);
  } catch {
    return null;
  }
}

/**
 * TASK-84 AC3: mirror the Sprite2D bridge diagnostics as validation
 * issues — the same mapping ProblemsTab (TASK-68) builds from the same
 * three getters, so the Validation Center and ProblemsTab counts agree.
 * Applied texture profiles are healthy state, not problems, and are
 * skipped. Returns [] when any getter is unavailable (mirrors the
 * ProblemsTab keep-last-known-empty behaviour for a one-shot fetch).
 */
async function getSpriteIssues(): Promise<ValidationIssue[]> {
  try {
    await waitForEngine();
  } catch {
    return [];
  }
  const [images, materials, textures] = await Promise.all([
    fetchDiagnosticList("get_sprite_image_diagnostics"),
    fetchDiagnosticList("get_sprite_material_diagnostics"),
    fetchDiagnosticList("get_texture_profile_diagnostics"),
  ]);
  if (images === null || materials === null || textures === null) {
    return [];
  }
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
 * @throws When the primary WASM validation bridge fails (TASK-343): the
 *   failure propagates so callers render an error state instead of a
 *   false "healthy" empty list. Secondary mirrors stay lenient ([]).
 *   The schema/AI queues are drained only after the WASM source succeeds,
 *   so a failed load never loses registered issues.
 */
export async function getAllValidationIssues(): Promise<ValidationIssue[]> {
  const wasmIssues = await getWasmIssues();
  const [overrideIssues, dirtyIssues, schemaIssues, aiFailures, spriteIssues] =
    await Promise.all([
      getOverrideResyncIssues().catch(() => []),
      getDirtySceneIssues().catch(() => []),
      Promise.resolve(getSchemaIssues()),
      Promise.resolve(getAIProposalFailures()),
      getSpriteIssues().catch(() => []),
    ]);

  // Dedupe by id (last wins) so totals match ProblemsTab, which merges
  // the same base + sprite sources through a by-id map.
  const byId = new Map<string, ValidationIssue>();
  for (const issue of [
    ...wasmIssues,
    ...overrideIssues,
    ...dirtyIssues,
    ...schemaIssues,
    ...aiFailures,
    ...spriteIssues,
  ]) {
    byId.set(issue.id, issue);
  }
  const all = [...byId.values()];

  // Sort: errors → warnings → info; within same severity sort by domain then code.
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
 * Backwards-compatible alias — existing callers that imported getValidationIssues
 * from this module continue to work without changes.
 * @deprecated Use getAllValidationIssues() for the unified aggregation.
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
