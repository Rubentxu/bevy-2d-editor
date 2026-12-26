/**
 * Single source of truth for multi-select inspector fields (TASK-474).
 *
 * Both the summary header (`useMultiSelectSummary`) and the field rows
 * (`InspectorPanel`'s MultiInspector) derive from ONE projection built
 * here, so they can never disagree. The projection is a pure function
 * of the scene document + the selected id set:
 *
 * - Selection order never matters: entities are taken in DOCUMENT
 *   order (one pass over `scene.entities` filtered by a Set), component
 *   types and field keys are collected in first-appearance order over
 *   that document order. AB and BA therefore produce identical fields
 *   and counts.
 * - A field key ABSENT on some selected entity is `unavailable` —
 *   distinct from an explicit `null` value, which is present. Only
 *   `homogeneous` and `mixed` fields are editable in group; an
 *   unavailable field is rendered disabled and never dispatches.
 * - No linear search per selected entity: entities are resolved with
 *   one document pass, components with one pass per entity. Cost is
 *   O(entities + components + fields x entities) for the projection.
 *
 * Destination contract shared with the Rust multi-edit alignment
 * (TASK-475): `resolveMultiEditDestinations` returns, in document
 * order and deduplicated, the requested entities that own the
 * component AND carry the (top-level) field key. Example — document
 * order [e2(T,{translation,rotation}), e1(T,{translation,rotation}),
 * e3(T,{rotation}), e4(no T)], request [e1,e2,e3,e4,e1] on T:
 * field "translation.x" -> ["e2","e1"]; field "rotation" -> ["e2","e1","e3"].
 * The UI only offers commits for fields present on every selected
 * owner of a shared type, so on reachable paths destinations are
 * exactly the projected entities; the resolver is the defensive
 * mirror of that rule for direct handler calls.
 */

export interface MultiEntityLike {
  id: string;
  components: ReadonlyArray<{
    type_id: string;
    values?: Record<string, unknown>;
  }>;
}

export interface MultiSceneLike {
  entities: ReadonlyArray<MultiEntityLike>;
}

export type MultiFieldState = "homogeneous" | "mixed" | "unavailable";

export interface MultiFieldProjection {
  fieldPath: string;
  state: MultiFieldState;
  /** Common value; only set when `state === "homogeneous"`. */
  value?: unknown;
  /** Up to 3 present values in document order; only for `mixed`. */
  sampleValues: unknown[];
  /** Present values in document order (all entities unless unavailable). */
  valuesAcross: unknown[];
  presentCount: number;
  absentCount: number;
}

export interface MultiTypeProjection {
  typeId: string;
  fields: MultiFieldProjection[];
}

export interface MultiSelectProjection {
  /** Selected entities found in the scene, in DOCUMENT order. */
  entityIds: string[];
  entityCount: number;
  /** Component types present on EVERY selected entity (document order). */
  sharedTypeIds: string[];
  sharedComponentCount: number;
  types: MultiTypeProjection[];
  /** Per-type mixed field paths (derived, compat with the old hook). */
  mixedFields: Array<{ typeId: string; mixedPaths: string[] }>;
  /** Per-type unavailable field paths (absent on >= 1 selected entity). */
  unavailableFields: Array<{ typeId: string; fieldPaths: string[] }>;
  /** Flat "typeId.fieldPath" list of mixed fields (derived). */
  allMixedPaths: string[];
  allUnavailablePaths: string[];
  headerLabel: string;
  hasMixedFields: boolean;
  hasUnavailableFields: boolean;
  hasSharedComponents: boolean;
}

/**
 * Stable key for a PRESENT value only. Absence is tracked separately
 * via hasOwnProperty, so `null` never collides with a missing key.
 * (Pre-existing caveat kept: JSON key order inside composite values
 * is assumed canonical from the Rust serializer.)
 */
export function presentValueKey(v: unknown): string {
  return JSON.stringify(v) ?? "undefined";
}

function hasKey(values: Record<string, unknown>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(values, key);
}

/**
 * Build the multi-select projection. Returns null when fewer than 2
 * selected ids resolve to scene entities (single/none selection keeps
 * the single-entity inspector, matching the previous hook contract).
 */
export function buildMultiSelectProjection(
  scene: MultiSceneLike | null,
  selectedIds: Set<string> | undefined,
): MultiSelectProjection | null {
  if (!scene || !selectedIds || selectedIds.size < 2) return null;

  // One pass over the document, in document order. Selection order
  // (Set iteration order) never influences the result.
  const entities = scene.entities.filter((e) => selectedIds.has(e.id));
  if (entities.length < 2) return null;
  const entityCount = entities.length;

  // Shared types: present on every entity. First component per type
  // per entity wins (same find-first semantics the inspector used).
  const typeOrder: string[] = [];
  const typeSeen = new Set<string>();
  const ownerCountByType = new Map<string, number>();
  // Per-entity first-component records, reused below for shared types.
  const firstByEntity: Array<Map<string, Record<string, unknown>>> = [];
  for (const entity of entities) {
    const firstByType = new Map<string, Record<string, unknown>>();
    for (const comp of entity.components) {
      if (!typeSeen.has(comp.type_id)) {
        typeSeen.add(comp.type_id);
        typeOrder.push(comp.type_id);
      }
      if (!firstByType.has(comp.type_id)) {
        firstByType.set(comp.type_id, comp.values ?? {});
      }
    }
    firstByEntity.push(firstByType);
    for (const typeId of firstByType.keys()) {
      ownerCountByType.set(typeId, (ownerCountByType.get(typeId) ?? 0) + 1);
    }
  }
  const sharedTypeIds = typeOrder.filter(
    (typeId) => ownerCountByType.get(typeId) === entityCount,
  );

  const valuesByType = new Map<string, Array<Record<string, unknown>>>();
  for (const typeId of sharedTypeIds) {
    valuesByType.set(
      typeId,
      firstByEntity.map((byType) => byType.get(typeId) ?? {}),
    );
  }

  const types: MultiTypeProjection[] = sharedTypeIds.map((typeId) => {
    const records = valuesByType.get(typeId)!;
    // Field union in first-appearance order over document-ordered records.
    const fieldOrder: string[] = [];
    const seen = new Set<string>();
    for (const values of records) {
      for (const key of Object.keys(values)) {
        if (!seen.has(key)) {
          seen.add(key);
          fieldOrder.push(key);
        }
      }
    }
    const fields: MultiFieldProjection[] = fieldOrder.map((fieldPath) => {
      const valuesAcross: unknown[] = [];
      let presentCount = 0;
      let firstKey: string | null = null;
      let allSame = true;
      for (const values of records) {
        if (!hasKey(values, fieldPath)) continue;
        presentCount++;
        const v = values[fieldPath];
        valuesAcross.push(v);
        const k = presentValueKey(v);
        if (firstKey === null) firstKey = k;
        else if (k !== firstKey) allSame = false;
      }
      const absentCount = entityCount - presentCount;
      if (absentCount > 0) {
        return {
          fieldPath,
          state: "unavailable",
          sampleValues: [],
          valuesAcross,
          presentCount,
          absentCount,
        };
      }
      if (allSame) {
        return {
          fieldPath,
          state: "homogeneous",
          value: valuesAcross[0],
          sampleValues: [],
          valuesAcross,
          presentCount,
          absentCount: 0,
        };
      }
      return {
        fieldPath,
        state: "mixed",
        sampleValues: valuesAcross.slice(0, 3),
        valuesAcross,
        presentCount,
        absentCount: 0,
      };
    });
    return { typeId, fields };
  });

  const mixedFields = types.map(({ typeId, fields }) => ({
    typeId,
    mixedPaths: fields
      .filter((f) => f.state === "mixed")
      .map((f) => f.fieldPath),
  }));
  const unavailableFields = types.map(({ typeId, fields }) => ({
    typeId,
    fieldPaths: fields
      .filter((f) => f.state === "unavailable")
      .map((f) => f.fieldPath),
  }));
  const allMixedPaths = mixedFields.flatMap(({ typeId, mixedPaths }) =>
    mixedPaths.map((p) => `${typeId}.${p}`),
  );
  const allUnavailablePaths = unavailableFields.flatMap(
    ({ typeId, fieldPaths }) => fieldPaths.map((p) => `${typeId}.${p}`),
  );

  const sharedComponentCount = sharedTypeIds.length;
  const parts: string[] = [`${entityCount} entities`];
  if (sharedComponentCount > 0) {
    // entityCount (not the type count) — "N share T" counts entities.
    parts.push(`${entityCount} share ${sharedTypeIds[0]}`);
    if (sharedComponentCount > 1) {
      parts.push(`${sharedComponentCount} shared components`);
    }
  }
  if (allMixedPaths.length > 0) {
    parts.push(
      `${allMixedPaths.length} mixed field${allMixedPaths.length !== 1 ? "s" : ""}`,
    );
  }
  if (allUnavailablePaths.length > 0) {
    parts.push(
      `${allUnavailablePaths.length} unavailable field${allUnavailablePaths.length !== 1 ? "s" : ""}`,
    );
  }

  return {
    entityIds: entities.map((e) => e.id),
    entityCount,
    sharedTypeIds,
    sharedComponentCount,
    types,
    mixedFields,
    unavailableFields,
    allMixedPaths,
    allUnavailablePaths,
    headerLabel: parts.join(" · "),
    hasMixedFields: allMixedPaths.length > 0,
    hasUnavailableFields: allUnavailablePaths.length > 0,
    hasSharedComponents: sharedComponentCount > 0,
  };
}

/**
 * Destinations for a group edit: requested entities, in DOCUMENT
 * order, deduplicated, that own the component and carry the field's
 * top-level key. Set-based membership (no `includes` scan per entity).
 * Exported so `handleSetFieldOnMultiple` and tests share one rule;
 * TASK-475 mirrors it in Rust (see module doc).
 */
export function resolveMultiEditDestinations(
  entities: ReadonlyArray<MultiEntityLike>,
  entityIds: Iterable<string>,
  typeId: string,
  fieldPath: string,
): string[] {
  const wanted = new Set(entityIds);
  const topKey = fieldPath.split(".")[0];
  const destinations: string[] = [];
  for (const entity of entities) {
    if (!wanted.has(entity.id)) continue;
    const comp = entity.components.find((c) => c.type_id === typeId);
    if (!comp) continue;
    const values = comp.values ?? {};
    if (!hasKey(values, topKey)) continue;
    destinations.push(entity.id);
  }
  return destinations;
}
