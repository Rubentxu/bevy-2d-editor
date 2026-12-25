/**
 * useProblems — shared problems snapshot for the Problems tab and its
 * dock badge (TASK-341).
 *
 * One fetch, one snapshot: BottomDock (badge) and ProblemsTab (list)
 * both read this store, so the badge can never disagree with the list
 * it stands for. A single store is also required by the source
 * itself: `getValidationIssues()` consumes the one-shot schema/AI
 * registries in validation-center (their getters clear the batch), so
 * a second independent fetch by the badge would drain issues before
 * the panel ever saw them.
 *
 * Semantics preserved from the former ProblemsTab-local fetching:
 * - base issues (`getValidationIssues`) are fetched on first
 *   subscription and again on panel mount (`refreshProblems`),
 *   in-flight deduped;
 * - sprite diagnostics are re-polled every 5s and merged by id
 *   (last wins), keeping the last known list when a getter is
 *   unavailable;
 * - `loading` stays true until the first base fetch settles.
 */
import { useSyncExternalStore } from "react";
import {
  getValidationIssues,
  type ValidationIssue,
} from "../services/validation-center";
import { getBridgeFn } from "../services/EditorGateway";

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

async function fetchDiagnostics(
  name: string,
): Promise<Record<string, unknown>[] | null> {
  const bridgeFn = getBridgeFn(name);
  if (typeof bridgeFn !== "function") return null;
  try {
    const raw = await (bridgeFn as () => Promise<unknown> | unknown)();
    return parseDiagnosticList(raw);
  } catch {
    return null;
  }
}

/**
 * TASK-68: mirror the Sprite2D bridge diagnostics as Problems issues so
 * the magenta fallback, the unapplied material preset, and the degraded
 * texture profile are visible beyond the Inspector card. Applied texture
 * profiles are healthy state, not problems, and are skipped. Returns null
 * when a getter is unavailable so the caller keeps the last known list.
 */
async function fetchSpriteIssues(): Promise<ValidationIssue[] | null> {
  const [images, materials, textures] = await Promise.all([
    fetchDiagnostics("get_sprite_image_diagnostics"),
    fetchDiagnostics("get_sprite_material_diagnostics"),
    fetchDiagnostics("get_texture_profile_diagnostics"),
  ]);
  if (images === null || materials === null || textures === null) {
    return null;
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

export interface ProblemsSnapshot {
  issues: ValidationIssue[];
  loading: boolean;
  /**
   * Message of the last base-fetch failure (TASK-343 made
   * `getValidationIssues` throw instead of returning a false empty
   * list). Surfaced here so callers can render an error state; the
   * badge simply counts the issues that did load.
   */
  error: string | null;
}

let baseIssues: ValidationIssue[] = [];
let spriteIssues: ValidationIssue[] = [];
let loaded = false;
let loadError: string | null = null;
let snapshot: ProblemsSnapshot = { issues: [], loading: true, error: null };
let baseInFlight: Promise<void> | null = null;
let started = false;
const listeners = new Set<() => void>();

function emit(): void {
  listeners.forEach((listener) => listener());
}

function recompute(): void {
  const byId = new Map<string, ValidationIssue>();
  for (const issue of [...baseIssues, ...spriteIssues]) {
    byId.set(issue.id, issue);
  }
  snapshot = { issues: [...byId.values()], loading: !loaded, error: loadError };
  emit();
}

function fetchBase(): Promise<void> {
  if (baseInFlight) return baseInFlight;
  baseInFlight = (async () => {
    try {
      baseIssues = await getValidationIssues();
      loadError = null;
    } catch (error) {
      console.warn("[useProblems] validation unavailable:", error);
      loadError = error instanceof Error ? error.message : String(error);
    } finally {
      loaded = true;
      baseInFlight = null;
      recompute();
    }
  })();
  return baseInFlight;
}

/**
 * TASK-382: sprite-derived issue ids (mirrors the id schemes minted by
 * `fetchSpriteIssues` here and `getSpriteIssues` in validation-center).
 * A successful sprite poll is the freshest truth for these codes — it
 * must also prune them from the cached base snapshot, or a diagnostic
 * already pruned at the bridge (asset cleared/substituted) would keep
 * rendering from `baseIssues` until the next base refetch.
 */
function isSpriteDerivedId(id: string): boolean {
  return (
    id.startsWith("sprite-image-") ||
    id.startsWith("sprite-material-") ||
    id.startsWith("texture-profile-")
  );
}

async function pollSprite(): Promise<void> {
  const next = await fetchSpriteIssues();
  if (next !== null) {
    spriteIssues = next;
    baseIssues = baseIssues.filter((i) => !isSpriteDerivedId(i.id));
    recompute();
  }
}

function ensureStarted(): void {
  if (started) return;
  started = true;
  void fetchBase();
  void pollSprite();
  // TASK-68 cadence, now at store lifetime so the dock badge stays
  // fresh while the Problems tab is not open.
  window.setInterval(() => void pollSprite(), 5000);
}

/** Re-run the base validation fetch (panel mount / manual refresh). */
export function refreshProblems(): Promise<void> {
  ensureStarted();
  return fetchBase();
}

function subscribe(listener: () => void): () => void {
  ensureStarted();
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): ProblemsSnapshot {
  return snapshot;
}

export function useProblems(): ProblemsSnapshot {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
