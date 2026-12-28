import { useCallback, useEffect, useRef, useState } from "react";
import { useScenes } from "./useScenes";
import { useSceneAssets } from "./useSceneAssets";
import { useCodeFiles } from "./useCodeFiles";
import { useAssetFiles } from "./useAssetFiles";
import { callBridge, callBridgeSync } from "../services/bridge-call";
import { sceneSwitch } from "../services/scenes";
import type { NavigationTarget } from "../types/navigation";

export type GlobalSearchResultType =
  | "scene"
  | "entity"
  | "scene-asset"
  | "logic-graph"
  | "source-file"
  | "asset-file"
  | "schema"
  | "validation-issue"
  | "command";

export interface GlobalSearchResult {
  type: GlobalSearchResultType;
  id: string;
  label: string;
  path: string;
  /** StableId of the entity this result refers to (entity type only). */
  entityId?: string;
  /** Optional handler invoked when user clicks the result. */
  onClick?: () => void;
}

interface IndexSources {
  scenes: ReturnType<typeof useScenes>["scenes"];
  sceneAssets: ReturnType<typeof useSceneAssets>["entries"];
  sourceFiles: ReturnType<typeof useCodeFiles>["files"];
  assetFiles: ReturnType<typeof useAssetFiles>["files"];
}

const MAX_RESULTS = 50;

/**
 * v0.82 — Global search index (Phase B: entity + command implemented).
 *
 * Builds a flat, in-memory index from the existing React hooks:
 * - Scenes (`useScenes`)
 * - Scene Assets (`useSceneAssets`)
 * - Source files (`useCodeFiles`)
 * - Asset files (`useAssetFiles`)
 *
 * Entity search within the active scene reads the live scene snapshot
 * (`get_scene_snapshot`, the document Hierarchy renders) with the
 * registry's `list_scene_entities` as fallback — see TASK-139.
 * Command results are populated by the consumer (SearchTab / CommandPalette)
 * via the `commandResults` prop — this hook merges them into the result stream.
 *
 * Search is case-insensitive substring matching, with prefix hits ranked
 * above mid-string hits. Results are capped at `MAX_RESULTS` to keep the
 * list scannable in the bottom dock.
 */
export function useGlobalSearch() {
  const { scenes } = useScenes();
  const { entries: sceneAssets } = useSceneAssets();
  const { files: sourceFiles } = useCodeFiles();
  const {
    files: assetFiles,
    stale: assetFilesStale,
    error: assetFilesError,
  } = useAssetFiles();

  const [results, setResults] = useState<GlobalSearchResult[]>([]);
  const [loading, setLoading] = useState(false);
  /** Consumer-supplied command results (e.g. from CommandPalette history). */
  const [commandResults, setCommandResults] = useState<GlobalSearchResult[]>(
    [],
  );

  // Mirror the polled collections into a ref so `search` can read the
  // latest snapshot without depending on them in its useCallback dep array
  // (the underlying hooks poll every 500ms/5s, so a direct dep would
  // re-fire search continuously while the user types).
  const indexRef = useRef<IndexSources>({
    scenes,
    sceneAssets,
    sourceFiles,
    assetFiles,
  });
  useEffect(() => {
    indexRef.current = { scenes, sceneAssets, sourceFiles, assetFiles };
  }, [scenes, sceneAssets, sourceFiles, assetFiles]);

  const search = useCallback(
    async (query: string): Promise<GlobalSearchResult[]> => {
      const q = query.trim().toLowerCase();
      if (q.length < 1) {
        setResults([]);
        setLoading(false);
        return [];
      }
      setLoading(true);
      try {
        const {
          scenes: s,
          sceneAssets: a,
          sourceFiles: f,
          assetFiles: af,
        } = indexRef.current;
        const out: GlobalSearchResult[] = [];

        // Scenes — match by name
        for (const scene of s) {
          if (scene.name.toLowerCase().includes(q)) {
            out.push({
              type: "scene",
              id: scene.id,
              label: scene.name,
              path: `Scene · ${scene.id}`,
            });
          }
        }

        // Scene Assets — match by logical_path or role
        for (const asset of a) {
          const haystack = `${asset.logical_path} ${asset.role}`.toLowerCase();
          if (haystack.includes(q)) {
            out.push({
              type: "scene-asset",
              id: asset.asset_id,
              label: asset.logical_path,
              path: `Scene Asset · ${asset.role}`,
            });
          }
        }

        // Source Files — match by name or path
        for (const file of f) {
          const haystack = `${file.path} ${file.name}`.toLowerCase();
          if (haystack.includes(q)) {
            out.push({
              type: "source-file",
              id: file.id,
              label: file.name || file.path,
              path: file.path,
            });
          }
        }

        // Asset Files — match by name, mime, or kind
        for (const file of af) {
          const haystack =
            `${file.name} ${file.mime_type} ${file.kind}`.toLowerCase();
          if (haystack.includes(q)) {
            out.push({
              type: "asset-file",
              id: file.id,
              label: file.name,
              path: file.path,
            });
          }
        }

        // Logic Graphs — match by logical_path
        const logicGraphs = await searchLogicGraphs(q);
        out.push(...logicGraphs);

        // Schemas — match by type_id or name
        const schemas = searchSchemas(q);
        out.push(...schemas);

        // Validation Issues — match by code or message
        const validationIssues = searchValidationIssues(q);
        out.push(...validationIssues);

        // Entity search — only within the currently active scene. The
        // live scene snapshot is the primary source (TASK-139): the
        // registry copy behind list_scene_entities lags UI edits made
        // while the scene stays active, so entities created/renamed
        // through the UI — dirty or just saved — were invisible here
        // while Hierarchy (which reads the snapshot) showed them.
        const activeScene = s.find((sc) => sc.is_active);
        await searchEntitiesInScene(q, activeScene?.id, out);

        // Merge command results (already filtered by query via SearchTab)
        out.push(
          ...commandResults.filter((r) => r.label.toLowerCase().includes(q)),
        );

        // Sort: prefix matches before substring; then alphabetically.
        out.sort((a, b) => {
          const aPrefix = a.label.toLowerCase().startsWith(q) ? 0 : 1;
          const bPrefix = b.label.toLowerCase().startsWith(q) ? 0 : 1;
          if (aPrefix !== bPrefix) return aPrefix - bPrefix;
          return a.label.localeCompare(b.label);
        });

        const capped = out.slice(0, MAX_RESULTS);
        setResults(capped);
        return capped;
      } finally {
        setLoading(false);
      }
    },
    // `search` is intentionally stable — it reads from indexRef and commandResults
    // instead of depending on the polled collections directly.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [commandResults],
  );

  // Reset loading flag when the underlying index changes mid-flight so the
  // UI doesn't get stuck on "Searching…" if a stale promise resolves last.
  useEffect(() => {
    setLoading(false);
  }, [scenes, sceneAssets, sourceFiles, assetFiles]);

  // TASK-722: the asset-file slice is shared per session with the rest
  // of the asset surfaces; stale/error let search views flag an
  // outdated asset-file index instead of presenting it as current.
  return {
    results,
    loading,
    search,
    setCommandResults,
    assetFilesStale,
    assetFilesError,
  };
}

// ── Entity search helper ──────────────────────────────────────────────────────

interface SceneEntity {
  stable_id: string;
  local_id: string;
  name: string;
}

async function searchEntitiesInScene(
  query: string,
  sceneId: string | undefined,
  out: GlobalSearchResult[],
): Promise<void> {
  if (typeof window === "undefined") return;
  const seen = new Set<string>();
  const pushMatches = (
    entities: { stableId: string; localId: string; name: string }[],
  ) => {
    for (const entity of entities) {
      if (seen.has(entity.stableId)) continue;
      seen.add(entity.stableId);
      if (entity.name.toLowerCase().includes(query)) {
        out.push({
          type: "entity",
          id: entity.stableId,
          entityId: entity.stableId,
          label: entity.name,
          path: `Entity · ${entity.localId}`,
        });
      }
    }
  };

  // TASK-139: primary source — the live active-scene snapshot, the
  // same document Hierarchy and the Inspector render. It reflects
  // dispatch edits (create/rename) immediately, dirty or saved. It
  // needs no polled scene index, so a freshly mounted palette finds
  // entities even before its first poll lands.
  try {
    const raw = callBridgeSync("get_scene_snapshot");
    const doc =
      typeof raw === "string" ? JSON.parse(raw) : (raw as SnapshotDoc | null);
    const entities: SnapshotEntity[] = Array.isArray(doc?.entities)
      ? doc.entities
      : [];
    pushMatches(
      entities
        .filter(
          (e: SnapshotEntity): e is SnapshotEntity =>
            typeof e?.id === "string" && typeof e?.name === "string",
        )
        .map((e: SnapshotEntity) => ({
          stableId: e.id,
          localId: e.local_id ?? e.id,
          name: e.name,
        })),
    );
  } catch {
    // WASM not ready or no scene loaded — the registry fallback below
    // still applies.
  }

  // Fallback — the scene-registry copy. It lags UI edits for the
  // active scene (synced only on scene swap), but covers engines or
  // scenes where a snapshot is unavailable. Deduped by stable id
  // above, so a stale registry entry never shadows the live name.
  if (!sceneId) return;
  try {
    const raw = callBridgeSync("list_scene_entities", sceneId);
    const entities: SceneEntity[] =
      typeof raw === "string" ? JSON.parse(raw) : raw;
    pushMatches(
      entities.map((e) => ({
        stableId: e.stable_id,
        localId: e.local_id,
        name: e.name,
      })),
    );
  } catch {
    // WASM not ready or scene has no entities — skip silently.
  }
}

interface SnapshotEntity {
  id: string;
  local_id?: string;
  name: string;
}

interface SnapshotDoc {
  entities?: SnapshotEntity[];
}

// ── Logic Graph search helper ──────────────────────────────────────────────────

interface LogicGraphCatalogEntry {
  asset_id: string;
  logical_path: string;
  builtin: boolean;
}

async function searchLogicGraphs(query: string): Promise<GlobalSearchResult[]> {
  if (typeof window === "undefined") return [];
  try {
    const raw = callBridgeSync("list_logic_graph_assets");
    const graphs: LogicGraphCatalogEntry[] =
      typeof raw === "string" ? JSON.parse(raw) : raw;
    return graphs
      .filter((g) => g.logical_path.toLowerCase().includes(query))
      .map((g) => ({
        type: "logic-graph" as const,
        id: g.asset_id,
        label: g.logical_path,
        path: g.builtin ? "Built-in Logic Graph" : "Logic Graph",
      }));
  } catch {
    return [];
  }
}

// ── Schema search helper ───────────────────────────────────────────────────────

interface SchemaEntry {
  type_id: string;
  name?: string;
}

function searchSchemas(query: string): GlobalSearchResult[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = callBridgeSync("list_schemas");
    const schemas: SchemaEntry[] =
      typeof raw === "string" ? JSON.parse(raw) : raw;
    return schemas
      .filter((s) => {
        const haystack = `${s.type_id} ${s.name ?? ""}`.toLowerCase();
        return haystack.includes(query);
      })
      .map((s) => ({
        type: "schema" as const,
        id: s.type_id,
        label: s.name ?? s.type_id,
        path: "Schema",
      }));
  } catch {
    return [];
  }
}

// ── Validation Issue search helper ─────────────────────────────────────────────

interface ValidationIssueEntry {
  id: string;
  code: string;
  message: string;
  severity: string;
  domain: string;
}

function searchValidationIssues(query: string): GlobalSearchResult[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = callBridgeSync("get_validation_issues_wasm");
    const issues: ValidationIssueEntry[] =
      typeof raw === "string" ? JSON.parse(raw) : raw;
    const q = query.toLowerCase();
    return issues
      .filter(
        (iss) =>
          iss.code.toLowerCase().includes(q) ||
          iss.message.toLowerCase().includes(q),
      )
      .map((iss) => ({
        type: "validation-issue" as const,
        id: iss.id,
        label: iss.code,
        path: `${iss.domain} · ${iss.severity}`,
      }));
  } catch {
    return [];
  }
}

// ── Result execution (TASK-95) ────────────────────────────────────────────────
// Shared by SearchTab and CommandPalette: the exact per-kind navigation
// SearchTab has always performed, extracted so the palette executes
// global results through the same route instead of duplicating it.

export interface GlobalSearchActionDeps {
  /** Consumer-supplied source navigation (App pendingNavigation). */
  onSourceNavigate?: (target: NavigationTarget) => void;
  /** Surfaces a failed navigation (toast in both consumers). */
  onError?: (message: string) => void;
}

function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export async function executeGlobalSearchResult(
  result: GlobalSearchResult,
  deps: GlobalSearchActionDeps = {},
): Promise<void> {
  const onError = deps.onError ?? (() => undefined);
  switch (result.type) {
    case "scene":
      try {
        await sceneSwitch(result.id);
      } catch (e) {
        onError(
          `Could not open scene "${result.label}": ${operationErrorText(e)}`,
        );
      }
      break;

    case "entity":
      if (result.entityId) {
        (window as any).__setSelectedEntityId?.(result.entityId);
      }
      break;

    case "scene-asset": {
      (window as any).__setEditorMode?.("asset-authoring");
      try {
        await (window as any).__openSceneAssetFromSearch?.(result.id);
      } catch (e) {
        onError(
          `Could not open asset "${result.label}": ${operationErrorText(e)}`,
        );
      }
      break;
    }

    case "source-file": {
      (window as any).__setEditorMode?.("code");
      deps.onSourceNavigate?.({ fileId: result.id, line: 1 });
      break;
    }

    case "asset-file": {
      const url = result.path.startsWith("http")
        ? result.path
        : `asset://opfs/${result.path}`;
      window.open(url, "_blank", "noopener");
      break;
    }

    case "logic-graph": {
      (window as any).__setEditorMode?.("logic");
      try {
        await (window as any).__openLogicGraphFromSearch?.(result.id);
      } catch (e) {
        onError(
          `Could not open logic graph "${result.label}": ${operationErrorText(e)}`,
        );
      }
      break;
    }

    case "schema": {
      (window as any).__setEditorMode?.("asset-authoring");
      (window as any).__focusSchemaFromSearch?.(result.id);
      break;
    }

    case "validation-issue": {
      (window as any).__openValidationCenter?.();
      (window as any).__navigateToValidationIssue?.(result.id);
      break;
    }

    case "command":
      if (result.onClick) result.onClick();
      break;
  }
}
