/**
 * changeset-verification — TASK-786 AC2: contrast an applied
 * ChangeSet's effect with an independent post-apply read.
 *
 * Pure over the preview diff and a scene snapshot value: no bridge,
 * no React. The ChangeWorkbench approval flow calls
 * `confirmAppliedEffect` with a fresh coherent observation taken
 * AFTER the apply lane returns; a success message without that read
 * never counts as confirmed. The Playground panel reuses
 * `diffDetailFromReportDetail` to render the same structured diff
 * (per-component fields, declared scope, capability route) the Rust
 * core returned in a preview/apply step detail.
 */

import type {
  ChangeSetDiff,
  ComponentDiff,
  ProposalScope,
} from "./EditorGateway";

export interface EffectConfirmation {
  confirmed: boolean;
  detail: string;
  /** Leaf fields (or identity checks) actually compared. */
  checkedFields: number;
}

function asRecord(v: unknown): Record<string, unknown> | null {
  return v !== null && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : null;
}

function stringArray(v: unknown): string[] {
  return Array.isArray(v)
    ? v.filter((x): x is string => typeof x === "string")
    : [];
}

/** Structural JSON equality (numbers strict: 100 !== "100"). */
function jsonEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    return (
      a.length === b.length && a.every((v, i) => jsonEqual(v, b[i]))
    );
  }
  const ra = asRecord(a);
  const rb = asRecord(b);
  if (ra && rb) {
    const ka = Object.keys(ra);
    const kb = Object.keys(rb);
    return (
      ka.length === kb.length &&
      ka.every((k) => k in rb && jsonEqual(ra[k], rb[k]))
    );
  }
  return false;
}

/** Dot-path lookup inside a component `values` payload. `undefined`
 * means the path is absent (distinct from a present null). */
function valueAtPath(values: unknown, path: string): unknown {
  let cur: unknown = values;
  for (const seg of path.split(".")) {
    const rec = asRecord(cur);
    if (!rec || !(seg in rec)) return undefined;
    cur = rec[seg];
  }
  return cur;
}

interface SnapshotEntity {
  id: string;
  name?: unknown;
  parent?: unknown;
  components: { type_id?: unknown; values?: unknown }[];
}

function entitiesOf(snapshot: unknown): SnapshotEntity[] {
  const root = Array.isArray(snapshot) ? null : asRecord(snapshot);
  const list = Array.isArray(snapshot)
    ? snapshot
    : Array.isArray(root?.entities)
      ? root.entities
      : [];
  const out: SnapshotEntity[] = [];
  for (const raw of list) {
    const rec = asRecord(raw);
    if (!rec || typeof rec.id !== "string") continue;
    out.push({
      id: rec.id,
      name: rec.name,
      parent: rec.parent,
      components: Array.isArray(rec.components)
        ? rec.components
            .map((c) => asRecord(c))
            .filter((c): c is Record<string, unknown> => c !== null)
            .map((c) => ({ type_id: c.type_id, values: c.values }))
        : [],
    });
  }
  return out;
}

function fail(detail: string, checked: number): EffectConfirmation {
  return { confirmed: false, detail, checkedFields: checked };
}

/**
 * Confirm, from an independent post-apply snapshot, that every
 * effect the preview diff declared is actually present: removed
 * entities gone; added/modified component fields equal their
 * previewed `after` values; removed components absent. Diffs from
 * older cores without `component_diffs` degrade to identity checks
 * (declared in the detail, never silently upgraded).
 */
export function confirmAppliedEffect(
  diff: ChangeSetDiff,
  snapshot: unknown,
): EffectConfirmation {
  const entities = new Map(entitiesOf(snapshot).map((e) => [e.id, e]));
  let checked = 0;

  for (const id of diff.removed_entities ?? []) {
    checked += 1;
    if (entities.has(id)) {
      return fail(
        `independent read still contains removed entity ${id}`,
        checked,
      );
    }
  }

  const componentDiffs: ComponentDiff[] = diff.component_diffs ?? [];
  if (componentDiffs.length === 0) {
    for (const id of [
      ...(diff.added_entities ?? []),
      ...(diff.modified_entities ?? []),
    ]) {
      checked += 1;
      if (!entities.has(id)) {
        return fail(
          `independent read is missing entity ${id} the preview declared`,
          checked,
        );
      }
    }
    return {
      confirmed: true,
      detail: `independent read confirms entity identities (${checked} checks; no per-component breakdown in this diff)`,
      checkedFields: checked,
    };
  }

  // Occurrence-aware component matching, mirroring the Rust diff.
  const used = new Map<string, Set<number>>();
  const takeComponent = (
    entity: SnapshotEntity,
    typeId: string,
  ): { values?: unknown } | null => {
    const key = `${entity.id}\n${typeId}`;
    const taken = used.get(key) ?? new Set<number>();
    used.set(key, taken);
    const idx = entity.components.findIndex(
      (c, i) => c.type_id === typeId && !taken.has(i),
    );
    if (idx < 0) return null;
    taken.add(idx);
    return entity.components[idx];
  };

  for (const cd of componentDiffs) {
    const entity = entities.get(cd.entity_id);
    if (cd.kind === "removed") {
      if (cd.component_type_id === "") {
        checked += 1;
        continue; // whole-entity removal already checked above
      }
      if (entity && takeComponent(entity, cd.component_type_id)) {
        return fail(
          `independent read still contains removed component ${cd.component_type_id} on entity ${cd.entity_id}`,
          checked,
        );
      }
      checked += 1;
      continue;
    }
    // added | modified
    if (!entity) {
      return fail(
        `independent read is missing entity ${cd.entity_id} the preview declared`,
        checked,
      );
    }
    if (cd.component_type_id === "") {
      for (const field of cd.fields) {
        checked += 1;
        const actual =
          field.path === "name"
            ? entity.name
            : field.path === "parent"
              ? (entity.parent ?? null)
              : undefined;
        if (actual === undefined || !jsonEqual(actual, field.after)) {
          return fail(
            `entity ${cd.entity_id} field ${field.path}: expected ${JSON.stringify(field.after)}, independent read shows ${JSON.stringify(actual ?? null)}`,
            checked,
          );
        }
      }
      continue;
    }
    const component = takeComponent(entity, cd.component_type_id);
    if (!component) {
      return fail(
        `independent read is missing component ${cd.component_type_id} on entity ${cd.entity_id}`,
        checked,
      );
    }
    for (const field of cd.fields) {
      checked += 1;
      const actual = valueAtPath(component.values, field.path);
      if (actual === undefined || !jsonEqual(actual, field.after)) {
        return fail(
          `entity ${cd.entity_id} component ${cd.component_type_id} field ${field.path}: expected ${JSON.stringify(field.after)}, independent read shows ${JSON.stringify(actual ?? null)}`,
          checked,
        );
      }
    }
  }

  return {
    confirmed: true,
    detail: `independent read confirms ${checked} field(s) across ${componentDiffs.length} component diff(s)`,
    checkedFields: checked,
  };
}

/** Structured preview/apply detail extracted from a playground step
 * detail payload (TASK-786): the Rust core's `diff` (with
 * per-component breakdowns), declared `scope` and capability route.
 * Returns null when the detail carries no usable diff — callers then
 * render nothing extra instead of guessing. */
export interface DiffDetail {
  diff: ChangeSetDiff;
  scope: ProposalScope | null;
  capability: string | null;
}

export function diffDetailFromReportDetail(
  detail: unknown,
): DiffDetail | null {
  const root = asRecord(detail);
  const rawDiff = root ? asRecord(root.diff) : null;
  if (!rawDiff) return null;
  const rawComponents = Array.isArray(rawDiff.component_diffs)
    ? rawDiff.component_diffs
    : [];
  const component_diffs: ComponentDiff[] = [];
  for (const raw of rawComponents) {
    const cd = asRecord(raw);
    if (
      !cd ||
      typeof cd.entity_id !== "string" ||
      typeof cd.component_type_id !== "string" ||
      (cd.kind !== "added" && cd.kind !== "removed" && cd.kind !== "modified")
    ) {
      continue;
    }
    const fields = Array.isArray(cd.fields)
      ? cd.fields
          .map((f) => asRecord(f))
          .filter(
            (f): f is Record<string, unknown> =>
              f !== null && typeof f.path === "string",
          )
          .map((f) => ({
            path: f.path as string,
            before: f.before,
            after: f.after,
          }))
      : [];
    component_diffs.push({
      entity_id: cd.entity_id,
      component_type_id: cd.component_type_id,
      kind: cd.kind,
      fields,
    });
  }
  const rawScope = root ? asRecord(root.scope) : null;
  const scope: ProposalScope | null = rawScope
    ? {
        surfaces: stringArray(rawScope.surfaces),
        entity_ids: stringArray(rawScope.entity_ids),
        instance_ids: stringArray(rawScope.instance_ids),
        component_type_ids: stringArray(rawScope.component_type_ids),
      }
    : null;
  return {
    diff: {
      added_entities: stringArray(rawDiff.added_entities),
      removed_entities: stringArray(rawDiff.removed_entities),
      modified_entities: stringArray(rawDiff.modified_entities),
      added_instances: stringArray(rawDiff.added_instances),
      removed_instances: stringArray(rawDiff.removed_instances),
      modified_instances: stringArray(rawDiff.modified_instances),
      component_diffs,
    },
    scope,
    capability:
      typeof root?.capability === "string" ? root.capability : null,
  };
}
