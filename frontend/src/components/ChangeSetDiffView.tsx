/**
 * ChangeSetDiffView — TASK-786 AC1/AC4 shared review rendering.
 *
 * Renders a Rust `ChangeSetDiff` the way the reviewer needs it:
 * per entity, per component, per field (`before → after`), with the
 * proposal's declared scope and the authorized capability route when
 * the receipt carries them, and a "Jump to entity" action per
 * affected entity (wired to the app selection by the host panel).
 * Pure rendering over the preview receipt — it applies nothing and
 * guesses nothing: entities without component breakdowns still list
 * from the identity lists, and removed entities get no jump button
 * (there is nothing left to jump to).
 */

import type {
  ChangeSetDiff,
  ComponentDiff,
  ProposalScope,
} from "../services/EditorGateway";

interface Props {
  diff: ChangeSetDiff;
  /** Declared scope from the preview receipt (AC4), when present. */
  scope?: ProposalScope | null;
  /** Authorized capability route from the receipt (AC4). */
  capability?: string | null;
  /** Jump-to-object wiring (app selection). Omit to hide buttons. */
  onJumpToEntity?: (entityId: string) => void;
  /** Test-id prefix; jump buttons are `${prefix}-jump-${entityId}`. */
  testIdPrefix?: string;
}

function fmtVal(v: unknown): string {
  if (v === undefined || v === null) return "—";
  return typeof v === "string" ? v : JSON.stringify(v);
}

interface EntityGroup {
  entityId: string;
  removed: boolean;
  diffs: ComponentDiff[];
}

export default function ChangeSetDiffView({
  diff,
  scope,
  capability,
  onJumpToEntity,
  testIdPrefix = "csdiff",
}: Props) {
  const componentDiffs = diff.component_diffs ?? [];
  const removedSet = new Set(diff.removed_entities ?? []);

  // Group component diffs by entity, first-mention order.
  const groups: EntityGroup[] = [];
  const byId = new Map<string, EntityGroup>();
  const groupFor = (entityId: string): EntityGroup => {
    let g = byId.get(entityId);
    if (!g) {
      g = { entityId, removed: removedSet.has(entityId), diffs: [] };
      byId.set(entityId, g);
      groups.push(g);
    }
    return g;
  };
  for (const cd of componentDiffs) groupFor(cd.entity_id).diffs.push(cd);
  // Identity-list entities without a component breakdown still list.
  for (const id of [
    ...(diff.added_entities ?? []),
    ...(diff.modified_entities ?? []),
    ...(diff.removed_entities ?? []),
  ]) {
    groupFor(id);
  }

  const instanceBits: string[] = [];
  if ((diff.added_instances ?? []).length > 0) {
    instanceBits.push(`added: ${diff.added_instances.join(", ")}`);
  }
  if ((diff.modified_instances ?? []).length > 0) {
    instanceBits.push(`modified: ${diff.modified_instances.join(", ")}`);
  }
  if ((diff.removed_instances ?? []).length > 0) {
    instanceBits.push(`removed: ${diff.removed_instances.join(", ")}`);
  }

  const scopeBits: string[] = [];
  if (scope) {
    if (scope.surfaces.length > 0) {
      scopeBits.push(`surfaces: ${scope.surfaces.join(", ")}`);
    }
    if (scope.entity_ids.length > 0) {
      scopeBits.push(`entities: ${scope.entity_ids.join(", ")}`);
    }
    if (scope.instance_ids.length > 0) {
      scopeBits.push(`instances: ${scope.instance_ids.join(", ")}`);
    }
    if (scope.component_type_ids.length > 0) {
      scopeBits.push(`components: ${scope.component_type_ids.join(", ")}`);
    }
  }

  return (
    <div className="csdiff" data-testid={`${testIdPrefix}-view`}>
      {(capability || scopeBits.length > 0) && (
        <p className="csdiff-route" data-testid={`${testIdPrefix}-route`}>
          {capability && (
            <span>
              Route: <code>{capability}</code>
              {scopeBits.length > 0 ? " · " : ""}
            </span>
          )}
          {scopeBits.length > 0 && <span>Scope: {scopeBits.join(" · ")}</span>}
        </p>
      )}
      {groups.length === 0 && instanceBits.length === 0 && (
        <p className="csdiff-empty">No changes in this preview.</p>
      )}
      {groups.map((group) => (
        <div
          key={group.entityId}
          className="csdiff-entity"
          data-testid={`${testIdPrefix}-entity-${group.entityId}`}
        >
          <div className="csdiff-entity-head">
            <strong>
              Entity {group.entityId}
              {group.removed ? " (removed)" : ""}
            </strong>
            {onJumpToEntity && !group.removed && (
              <button
                type="button"
                className="csdiff-jump"
                data-testid={`${testIdPrefix}-jump-${group.entityId}`}
                onClick={() => onJumpToEntity(group.entityId)}
                title={`Select entity ${group.entityId} in the editor`}
              >
                Jump to entity
              </button>
            )}
          </div>
          <ul className="csdiff-fields">
            {group.diffs.map((cd, i) => (
              <li
                key={`${cd.component_type_id}-${cd.kind}-${i}`}
                data-testid={`${testIdPrefix}-component-${group.entityId}-${cd.component_type_id || "entity"}`}
              >
                <span className="csdiff-component">
                  {cd.component_type_id || "entity record"}
                </span>{" "}
                <span className={`csdiff-kind csdiff-kind--${cd.kind}`}>
                  {cd.kind}
                </span>
                {": "}
                {cd.fields
                  .map(
                    (f) => `${f.path} ${fmtVal(f.before)} → ${fmtVal(f.after)}`,
                  )
                  .join("; ")}
              </li>
            ))}
          </ul>
        </div>
      ))}
      {instanceBits.length > 0 && (
        <p className="csdiff-instances">
          Scene instances — {instanceBits.join(" · ")}
        </p>
      )}
    </div>
  );
}
