import { useMemo } from "react";
import type { SceneDocument } from "../hooks/useSceneState";
import {
  buildMultiSelectProjection,
  type MultiSelectProjection,
} from "./multiSelectProjection";

/**
 * Per-field mixed-value result.
 * `paths` is the list of field paths that are mixed across the selection.
 */
export interface MixedFieldPaths {
  typeId: string;
  mixedPaths: string[];
}

/**
 * Summary result returned by `useMultiSelectSummary`.
 *
 * TASK-474: every field is derived from the single projection built by
 * `buildMultiSelectProjection` (see ./multiSelectProjection) — the same
 * projection the inspector rows render from — so header counts and rows
 * cannot disagree, and selection order never changes the result.
 */
export interface MultiSelectSummary {
  /** Number of selected entities. */
  entityCount: number;
  /** Number of component types shared by ALL selected entities. */
  sharedComponentCount: number;
  /** Component type IDs that appear on every selected entity. */
  sharedTypeIds: string[];
  /** Per-component mixed field paths. */
  mixedFields: MixedFieldPaths[];
  /** Per-component unavailable field paths (absent on >= 1 entity). */
  unavailableFields: Array<{ typeId: string; fieldPaths: string[] }>;
  /**
   * Flat list of all mixed field paths (dot-joined "typeId.fieldPath").
   * Useful for `data-mixed` attribute driven styling.
   */
  allMixedPaths: string[];
  /** Flat list of all unavailable field paths ("typeId.fieldPath"). */
  allUnavailablePaths: string[];
  /**
   * Human-readable summary string for the inspector header.
   * e.g. "6 entities · 4 share Sprite2D · 2 mixed fields"
   */
  headerLabel: string;
  /**
   * Whether the selection has any mixed fields at all.
   */
  hasMixedFields: boolean;
  /** Whether any field is absent on some selected entity. */
  hasUnavailableFields: boolean;
  /**
   * Whether the selection has any common (shared) components.
   */
  hasSharedComponents: boolean;
  /** The single projection this summary (and the rows) derive from. */
  projection: MultiSelectProjection;
}

/**
 * `useMultiSelectProjection` — the one multi-select computation.
 * Returns null for < 2 selected entities (single-entity inspector).
 */
export function useMultiSelectProjection(
  scene: SceneDocument | null,
  selectedIds: Set<string> | undefined,
): MultiSelectProjection | null {
  return useMemo(
    () => buildMultiSelectProjection(scene, selectedIds),
    [scene, selectedIds],
  );
}

/**
 * `useMultiSelectSummary` — shared hook for multi-select inspector.
 *
 * Accepts the current `scene` and `selectedIds` set.
 * Returns summary data for rendering the multi-select header and
 * mixed-value affordances.
 *
 * Usage:
 * ```
 * const summary = useMultiSelectSummary(scene, selectedIds);
 * // summary.headerLabel → "6 entities · 4 share Sprite2D · 2 mixed fields"
 * ```
 */
export function useMultiSelectSummary(
  scene: SceneDocument | null,
  selectedIds: Set<string> | undefined,
): MultiSelectSummary | null {
  const projection = useMultiSelectProjection(scene, selectedIds);
  return useMemo(() => {
    if (!projection) return null;
    return {
      entityCount: projection.entityCount,
      sharedComponentCount: projection.sharedComponentCount,
      sharedTypeIds: projection.sharedTypeIds,
      mixedFields: projection.mixedFields,
      unavailableFields: projection.unavailableFields,
      allMixedPaths: projection.allMixedPaths,
      allUnavailablePaths: projection.allUnavailablePaths,
      headerLabel: projection.headerLabel,
      hasMixedFields: projection.hasMixedFields,
      hasUnavailableFields: projection.hasUnavailableFields,
      hasSharedComponents: projection.hasSharedComponents,
      projection,
    };
  }, [projection]);
}
