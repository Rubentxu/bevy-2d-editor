/**
 * TASK-29 — pure hierarchy index for HierarchyPanel.
 *
 * Extracted from the panel so the derivation is testable from Node
 * without React (the repo has no Vitest; Playwright's Node runner is
 * the idiom, see TASK-17/18). Colocated with the panel — not a
 * service — because it does no IO and no other component needs it.
 * It must stay free of bridge-call imports and `window.*` writes
 * (TASK-19 fitness).
 *
 * Well-formed-tree semantics match the legacy per-row `entityDepth`
 * walk in HierarchyPanel:
 * - depth = number of ancestors reachable via `parent` links;
 * - a missing parent stops the walk (child of a missing parent is
 *   depth 0, grandchildren count the existing ancestors only);
 * - duplicate ids resolve first-wins (legacy `Array.find`).
 *
 * Malformed trees (parent cycles, missing parents) never hang:
 * depth resolution is iterative with a per-walk visited map, the
 * cycle-closing edge is cut, and every anomaly is reported in
 * `warnings` so the panel can surface a contextual warning. Cyclic
 * members get depths from the cycle entry (entry = 0); entities
 * below a cycle stack on top of it.
 */

export interface HierarchyEntityRef {
  id: string;
  name: string;
  parent?: string | null;
}

export type HierarchyWarning =
  | { kind: "cycle"; entityIds: string[] }
  | { kind: "missing-parent"; entityId: string; parentId: string };

export interface HierarchyIndex<E extends HierarchyEntityRef> {
  /** id -> entity (first occurrence wins for duplicate ids). */
  entityById: Map<string, E>;
  /** resolved parent id -> child rows; `null` key = root bucket. */
  childrenByParent: Map<string | null, E[]>;
  /**
   * id -> resolved parent: the raw `parent` when it exists and is not
   * a cycle-closing edge, otherwise `null` (root / orphan / cut).
   */
  parentById: Map<string, string | null>;
  /** id -> indentation depth (0 = root level). */
  depthById: Map<string, number>;
  /** ids that belong to a parent cycle. */
  cyclicIds: Set<string>;
  /** ids whose raw parent id does not exist in the scene. */
  orphanedIds: Set<string>;
  /** one entry per distinct cycle and per missing-parent entity. */
  warnings: HierarchyWarning[];
}

export function buildHierarchyIndex<E extends HierarchyEntityRef>(
  entities: readonly E[],
): HierarchyIndex<E> {
  const entityById = new Map<string, E>();
  for (const entity of entities) {
    if (!entityById.has(entity.id)) entityById.set(entity.id, entity);
  }

  const warnings: HierarchyWarning[] = [];
  const cyclicIds = new Set<string>();
  const orphanedIds = new Set<string>();
  const depthById = new Map<string, number>();
  const cutEdges = new Set<string>();
  const reportedCycles = new Set<string>();

  for (const entity of entityById.values()) {
    const parent = entity.parent ?? null;
    if (parent !== null && !entityById.has(parent)) {
      orphanedIds.add(entity.id);
      warnings.push({
        kind: "missing-parent",
        entityId: entity.id,
        parentId: parent,
      });
    }
  }

  for (const startId of entityById.keys()) {
    if (depthById.has(startId)) continue;
    const path: string[] = [];
    const posInPath = new Map<string, number>();
    let current = startId;
    let assigned = false;
    let lastDepth = 0;
    for (;;) {
      const known = depthById.get(current);
      if (known !== undefined) {
        lastDepth = known + 1;
        break;
      }
      const cycleStart = posInPath.get(current);
      if (cycleStart !== undefined) {
        const members = path.slice(cycleStart);
        for (const id of members) cyclicIds.add(id);
        const key = [...members].sort().join("\0");
        if (!reportedCycles.has(key)) {
          reportedCycles.add(key);
          warnings.push({ kind: "cycle", entityIds: members });
        }
        cutEdges.add(`${path[path.length - 1]}\0${current}`);
        for (let i = cycleStart; i < path.length; i += 1) {
          depthById.set(path[i], i - cycleStart);
        }
        let prefixDepth = path.length - cycleStart;
        for (let i = cycleStart - 1; i >= 0; i -= 1) {
          depthById.set(path[i], prefixDepth);
          prefixDepth += 1;
        }
        assigned = true;
        break;
      }
      const entity = entityById.get(current);
      if (!entity) {
        // Unreachable: `current` is only advanced to parents checked
        // against entityById. Treat as root for safety.
        lastDepth = 0;
        break;
      }
      posInPath.set(current, path.length);
      path.push(current);
      const parent = entity.parent ?? null;
      if (parent === null || !entityById.has(parent)) {
        lastDepth = 0;
        break;
      }
      current = parent;
    }
    if (!assigned) {
      for (let i = path.length - 1; i >= 0; i -= 1) {
        depthById.set(path[i], lastDepth);
        lastDepth += 1;
      }
    }
  }

  const parentById = new Map<string, string | null>();
  const childrenByParent = new Map<string | null, E[]>();
  for (const entity of entities) {
    const rawParent = entity.parent ?? null;
    const resolved =
      rawParent !== null &&
      entityById.has(rawParent) &&
      !cutEdges.has(`${entity.id}\0${rawParent}`)
        ? rawParent
        : null;
    if (!parentById.has(entity.id)) parentById.set(entity.id, resolved);
    const bucket = childrenByParent.get(resolved) ?? [];
    bucket.push(entity);
    childrenByParent.set(resolved, bucket);
  }

  return {
    entityById,
    childrenByParent,
    parentById,
    depthById,
    cyclicIds,
    orphanedIds,
    warnings,
  };
}

/**
 * Ancestor ids of `entityId`, root-first. Empty for roots and unknown
 * ids. Cycle-safe: resolved parents already cut cycle edges, and the
 * visited guard keeps the walk finite regardless.
 */
export function ancestorIds<E extends HierarchyEntityRef>(
  index: HierarchyIndex<E>,
  entityId: string,
): string[] {
  return collectAncestors(index, entityId);
}

function collectAncestors<E extends HierarchyEntityRef>(
  index: HierarchyIndex<E>,
  entityId: string,
  included?: ReadonlySet<string>,
): string[] {
  const chain: string[] = [];
  const visited = new Set<string>([entityId]);
  let current = index.parentById.get(entityId) ?? null;
  // An included ancestor already has its entire branch in the search result.
  while (current !== null && !included?.has(current) && !visited.has(current)) {
    visited.add(current);
    chain.push(current);
    current = index.parentById.get(current) ?? null;
  }
  return chain.reverse();
}

/**
 * Ids to show for a search query: name matches (case-insensitive
 * substring on the trimmed query, the panel's legacy semantics) plus
 * every ancestor of a match, so matches keep their tree context.
 * Returns `null` for a blank query (show everything).
 */
export function visibleIdsForSearch<E extends HierarchyEntityRef>(
  index: HierarchyIndex<E>,
  query: string,
): Set<string> | null {
  const needle = query.trim().toLowerCase();
  if (needle === "") return null;
  const visible = new Set<string>();
  for (const entity of index.entityById.values()) {
    if (visible.has(entity.id)) continue;
    if (entity.name.toLowerCase().includes(needle)) {
      visible.add(entity.id);
      for (const ancestorId of collectAncestors(index, entity.id, visible)) {
        visible.add(ancestorId);
      }
    }
  }
  return visible;
}

/**
 * Entities visible under `query`, in original array order (the
 * panel's legacy row order). Blank query returns every entity.
 */
export function searchVisibleEntities<E extends HierarchyEntityRef>(
  entities: readonly E[],
  index: HierarchyIndex<E>,
  query: string,
): E[] {
  const visible = visibleIdsForSearch(index, query);
  if (visible === null) return [...entities];
  return entities.filter((entity) => visible.has(entity.id));
}
