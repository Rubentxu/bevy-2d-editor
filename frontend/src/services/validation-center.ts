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
    | "catalog"
    | "override"
    | "export"
    | "schema"
    | "dirty"
    | "logic"
    | "ai"
    | "other";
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
  /**
   * Typed `kind:id` reference of the resource this diagnostic
   * points at (TASK-787): the missing target of a dangling
   * reference, else the holder. Mirrors the Rust
   * `ValidationIssue.resource_ref` the doctor projection emits.
   */
  resource_ref?: string;
  /** Typed `kind:id` reference of the artifact holding the defect (TASK-787). */
  holder_ref?: string;
  /** Revision token of the diagnosed state (TASK-787); the same token the agentic doctor query reports. */
  revision?: string;
  /** Measured cause trail, verbatim from the producer (TASK-787). */
  cause?: string;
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
  /** Asset the diagnostic points at, when the target is an asset (TASK-787). */
  assetId?: string;
  /** Scene the diagnostic belongs to (TASK-787). */
  sceneId?: string;
  /** Typed `kind:id` resource reference (TASK-787). */
  resourceRef?: string;
  /** Typed `kind:id` holder reference (TASK-787). */
  holderRef?: string;
}

/**
 * Where an issue's "go to source" may land (TASK-787). `none` is
 * the honest no-target outcome: the view offers the copiable
 * diagnostic and navigates nowhere — never to some other entity.
 */
export type ValidationIssueTarget =
  | { kind: "entity"; entityId: string }
  | { kind: "rig"; resourceRef: string }
  | { kind: "asset"; assetId: string }
  | { kind: "scene"; sceneId: string }
  | { kind: "none" };

const RIG_ARTIFACT_KINDS = new Set([
  "bone",
  "clip",
  "skeleton",
  "slot",
  "skin",
  "attachment",
]);

/**
 * Resolve the surface that owns an issue, by reference priority:
 * the holder entity first (a missing-texture sprite opens the
 * entity whose Sprite2D references it, with the asset field
 * focused), then rig artifacts (bone/clip/… open the Rig Studio),
 * then the asset itself, then the scene. An issue with no
 * resolvable reference resolves to `none`.
 */
export function resolveValidationIssueTarget(
  issue: ValidationIssue,
): ValidationIssueTarget {
  if (issue.affected_entity_id) {
    return { kind: "entity", entityId: issue.affected_entity_id };
  }
  const ref = issue.resource_ref ?? issue.holder_ref;
  if (ref) {
    const kind = ref.slice(0, ref.indexOf(":"));
    if (RIG_ARTIFACT_KINDS.has(kind)) {
      return { kind: "rig", resourceRef: ref };
    }
  }
  if (issue.affected_asset_id) {
    return { kind: "asset", assetId: issue.affected_asset_id };
  }
  if (issue.affected_scene_id) {
    return { kind: "scene", sceneId: issue.affected_scene_id };
  }
  return { kind: "none" };
}

/**
 * The copiable form of a diagnostic (TASK-787 AC3): one line per
 * fact, in the same vocabulary the agentic doctor query reports —
 * code, resource, holder, revision, cause — so the text pasted
 * into a report carries exactly what the view showed, including
 * when no resource resolves and nothing can be opened.
 */
export function formatValidationDiagnosticCopy(issue: ValidationIssue): string {
  const resource =
    issue.resource_ref ??
    issue.affected_asset_id ??
    issue.affected_entity_id ??
    issue.affected_scene_id ??
    "(unresolved)";
  const lines = [
    `code: ${issue.code}`,
    `resource: ${resource}`,
    `message: ${issue.message}`,
  ];
  if (issue.holder_ref) lines.push(`holder: ${issue.holder_ref}`);
  if (
    issue.affected_entity_id &&
    issue.holder_ref !== issue.affected_entity_id
  ) {
    lines.push(`entity: ${issue.affected_entity_id}`);
  }
  if (issue.revision) lines.push(`revision: ${issue.revision}`);
  if (issue.cause) lines.push(`cause: ${issue.cause}`);
  return lines.join("\n");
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

/**
 * Silently remember `issue` as the pending focus (TASK-787):
 * unlike `requestValidationFocus` this dispatches no event, so a
 * mounted center does not consume it immediately. Used by the
 * center's own "go to source": after the user opens the resource
 * and comes back (center closed/reopened), the mount fetch
 * applies this pending focus and reselects the same diagnostic.
 */
export function rememberValidationFocus(issue: ValidationIssue): void {
  _pendingFocus = { issueId: issue.id, issue };
}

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
  resource_ref?: string;
  holder_ref?: string;
  revision?: string;
  cause?: string;
}

/**
 * Get all validation issues from Rust/WASM: catalog warnings, export warnings,
 * and logic validation issues.
 */
async function getWasmIssues(): Promise<ValidationIssue[]> {
  // No catch→[] here (TASK-701): an engine/bridge failure must reach
  // the aggregator so it is classified `invalid`/`absent` for the
  // primary slice instead of masquerading as a valid empty list.
  await waitForEngine();
  const raw = await callBridge("get_validation_issues_wasm");
  const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (!Array.isArray(parsed)) {
    throw new Error("invalid validation payload: expected an array");
  }
  return (parsed as WasmValidationIssue[]).map((iss) => ({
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
  // No catch→[] (TASK-701): failures propagate to the aggregator's
  // per-source classification (override slice invalid/absent).
  await waitForEngine();
  const result = await callBridge("get_resync_reports");
  const parsed: unknown =
    typeof result === "string" ? JSON.parse(result) : result;
  if (!Array.isArray(parsed)) {
    throw new Error("invalid resync payload: expected an array");
  }
  const reports = parsed as Array<[string, ResyncReport]>;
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
  // No catch→[] (TASK-701): failures propagate to the aggregator's
  // per-source classification (dirty slice invalid/absent).
  await waitForEngine();
  const result = await callBridge("list_scenes_extended");
  const parsed: unknown =
    typeof result === "string" ? JSON.parse(result) : result;
  if (!Array.isArray(parsed)) {
    throw new Error("invalid scenes payload: expected an array");
  }
  return parsed as SceneInfo[];
}

async function getDirtySceneIssues(): Promise<ValidationIssue[]> {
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

/**
 * Per-source query generations (TASK-701). Each counter is allocated
 * when a fetch for that source *starts*, so an observation carries the
 * sequence of the query that produced it even when overlapping
 * queries finish out of order: a late-finishing older query bears a
 * smaller generation than the newer query that already applied, and
 * holders (`useProblems`) drop it instead of letting it overwrite
 * fresher information. Sources are independent: primary, override,
 * dirty and sprite each keep their own counter, status and last
 * valid read.
 */
export type ValidationSourceId = "primary" | "override" | "dirty" | "sprite";

const _sourceGenerations: Record<ValidationSourceId, number> = {
  primary: 0,
  override: 0,
  dirty: 0,
  sprite: 0,
};

function nextSourceGeneration(source: ValidationSourceId): number {
  _sourceGenerations[source] += 1;
  return _sourceGenerations[source];
}

/**
 * TASK-721: allocate the next sprite-diagnostics generation. Shared by the
 * TASK-675 sprite poll and the session-scoped diagnostics observation store
 * so the two producers feed the same monotonic guard in `useProblems`
 * (a late older sprite observation is still dropped, whichever lane read
 * it).
 */
export function nextSpriteDiagnosticsGeneration(): number {
  return nextSourceGeneration("sprite");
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

/**
 * Discriminated sprite-diagnostics observation (TASK-675), stamped
 * with the sprite query generation allocated at fetch start
 * (TASK-701) so holders can drop a late-finishing older poll.
 */
export type SpriteIssuesResult =
  | {
      status: "available";
      issues: ValidationIssue[];
      generation?: number;
      observedAt?: number;
    }
  | { status: "invalid"; error: string; generation?: number }
  | { status: "absent"; error: string; generation?: number };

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
    // TASK-787: the diagnostic now names the referencing entity
    // (Rust producer records it; older payloads omit it). With it,
    // "go to source" opens that entity — the resolvable holder —
    // instead of trying to open the missing asset itself.
    const entity = String(d.entity ?? "");
    const entityId = entity.startsWith("entity ")
      ? entity.slice("entity ".length)
      : entity;
    issues.push({
      id: `sprite-image-${asset}`,
      severity: "error",
      category: "catalog",
      domain: "asset",
      code: "sprite_image_not_found",
      message: `Sprite image "${asset}" not found — showing magenta fallback. ${String(d.error ?? "")}`,
      affected_entity_id: entityId || undefined,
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
  // Generation allocated at fetch start (TASK-701): if this poll
  // finishes after a newer one already applied, its smaller
  // generation tells the holder to drop it. TASK-721 shares the
  // allocator with the diagnostics observation store.
  const generation = nextSpriteDiagnosticsGeneration();
  try {
    await waitForEngine();
  } catch (error) {
    return {
      status: "absent",
      error: `engine not ready: ${errorText(error)}`,
      generation,
    };
  }
  const [images, materials, textures] = await Promise.all([
    fetchDiagnosticList("get_sprite_image_diagnostics"),
    fetchDiagnosticList("get_sprite_material_diagnostics"),
    fetchDiagnosticList("get_texture_profile_diagnostics"),
  ]);
  if (images.status !== "available") return { ...images, generation };
  if (materials.status !== "available") return { ...materials, generation };
  if (textures.status !== "available") return { ...textures, generation };
  return {
    status: "available",
    issues: mapSpriteDiagnostics(images.items, materials.items, textures.items),
    generation,
    observedAt: Date.now(),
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
 * One source's slice of an aggregation pass (TASK-701): primary,
 * override, dirty and sprite each report their own discriminated
 * status, the generation allocated when that source's fetch started,
 * and their own items/timestamp when `available`. A failed slice
 * carries no items — holders keep their last valid read for that
 * source and mark it stale instead of retiring it as empty.
 */
export type ValidationSourceObservation =
  | {
      status: "available";
      items: ValidationIssue[];
      generation: number;
      observedAt: number;
    }
  | { status: "invalid" | "absent"; error: string; generation: number };

export type ValidationSourceObservations = Record<
  ValidationSourceId,
  ValidationSourceObservation
>;

/**
 * Discriminated result of one full validation aggregation (TASK-675,
 * per-source since TASK-701). The top-level status still describes
 * the primary WASM source (`invalid` = present payload could not be
 * decoded, `absent` = primary getter unavailable); the secondary
 * sources ride along in `sources` from the same pass — including on
 * a primary failure, so a valid `[]` from override/dirty/sprite
 * clears only its own slice while the primary slice stays stale.
 * `available` carries the non-sprite issues of the slices that
 * succeeded (WASM, override, dirty, schema, AI) plus the sprite
 * slice's own discriminated result, so no failure masquerades as a
 * valid empty list. Never throws.
 */
export type ValidationIssuesResult =
  | {
      status: "available";
      /** Aggregated issues of the available non-sprite slices (WASM, override, dirty, schema, AI). */
      issues: ValidationIssue[];
      /** Sprite slice of the same fetch, discriminated on its own. */
      sprite: SpriteIssuesResult;
      /** Per-source observations of this pass (TASK-701), when present. */
      sources?: ValidationSourceObservations;
      /** Schema/AI issues drained by this pass (empty unless primary succeeded). */
      localIssues?: ValidationIssue[];
      /** Primary source generation of this pass. */
      generation: number;
      /** When this observation was taken (epoch ms). */
      observedAt: number;
    }
  | {
      status: "invalid" | "absent";
      error: string;
      /** Per-source observations of this pass, when fetched (TASK-701). */
      sources?: ValidationSourceObservations;
      sprite?: SpriteIssuesResult;
    };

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
 * Classify one source failure (TASK-701): a missing getter / engine
 * not ready is `absent`, a present-but-undecodable payload (or any
 * other bridge throw) is `invalid`. The error names the bridge call.
 */
function fetchValidationSource(
  source: Exclude<ValidationSourceId, "sprite">,
  label: string,
  fetcher: () => Promise<ValidationIssue[]>,
): Promise<ValidationSourceObservation> {
  const generation = nextSourceGeneration(source);
  return fetcher().then(
    (items): ValidationSourceObservation => ({
      status: "available",
      items,
      generation,
      observedAt: Date.now(),
    }),
    (error: unknown): ValidationSourceObservation => {
      const message = errorText(error);
      const status = /export not available|not ready|unavailable/i.test(message)
        ? "absent"
        : "invalid";
      return { status, error: `${label}: ${message}`, generation };
    },
  );
}

function spriteSourceObservation(
  sprite: SpriteIssuesResult,
): ValidationSourceObservation {
  const generation = sprite.generation ?? 0;
  if (sprite.status === "available") {
    return {
      status: "available",
      items: sprite.issues,
      generation,
      observedAt: sprite.observedAt ?? Date.now(),
    };
  }
  return { status: sprite.status, error: sprite.error, generation };
}

/**
 * One discriminated aggregation pass (TASK-675, per-source since
 * TASK-701): every source — primary, override, dirty, sprite — is
 * fetched and reported on its own, with no catch→[] anywhere, so a
 * failed source never retires its alerts as if a valid empty list
 * had arrived. The schema/AI queues are drained only after the
 * primary source succeeds, so a failed load never loses registered
 * issues; when the primary fails, the secondary observations from
 * the same pass still ride along so their slices can move (or be
 * cleared by a valid `[]`) independently. Never throws.
 */
export async function getAllValidationIssuesResult(): Promise<ValidationIssuesResult> {
  const primary = await fetchValidationSource(
    "primary",
    "get_validation_issues_wasm",
    getWasmIssues,
  );
  const localIssues =
    primary.status === "available"
      ? [...getSchemaIssues(), ...getAIProposalFailures()]
      : [];
  const [override, dirty, sprite] = await Promise.all([
    fetchValidationSource(
      "override",
      "get_resync_reports",
      getOverrideResyncIssues,
    ),
    fetchValidationSource("dirty", "list_scenes_extended", getDirtySceneIssues),
    fetchSpriteIssues(),
  ]);
  const sources: ValidationSourceObservations = {
    primary,
    override,
    dirty,
    sprite: spriteSourceObservation(sprite),
  };
  if (primary.status !== "available") {
    return { status: primary.status, error: primary.error, sources, sprite };
  }
  return {
    status: "available",
    issues: dedupeAndSortIssues([
      ...primary.items,
      ...(override.status === "available" ? override.items : []),
      ...(dirty.status === "available" ? dirty.items : []),
      ...localIssues,
    ]),
    sprite,
    sources,
    localIssues,
    generation: primary.generation,
    observedAt: Date.now(),
  };
}

export async function getAllValidationIssues(): Promise<ValidationIssue[]> {
  const result = await getAllValidationIssuesResult();
  if (result.status !== "available") {
    // TASK-343: the primary failure propagates so callers render an
    // error state instead of a false "healthy" empty list.
    throw new Error(result.error);
  }
  // Secondary sources stay lenient here: a failed override/dirty/
  // sprite slice contributes nothing to this legacy flat list, while
  // the discriminated result above surfaces each slice's own status
  // to `useProblems` (TASK-701).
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
