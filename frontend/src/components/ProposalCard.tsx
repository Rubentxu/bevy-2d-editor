/**
 * ProposalCard — displays a single AI-suggested command batch.
 *
 * Shows the rationale, model name, the list of commands formatted with
 * type / target entity / key parameters, and Apply / Discard action buttons.
 *
 * v2 extensions (AI Panel v2 — PR4):
 * - Risk preview badge derived from command types
 * - Validation impact summary based on validationErrors presence
 * - Task mode awareness (ask/propose/fix/generate/review)
 */

import { CommandEnvelope } from "../services/ai-assistant";
import type { TaskMode } from "./AIAssistantPanel";

interface Props {
  rationale: string;
  model?: string;
  commands: CommandEnvelope[];
  validationErrors: string[];
  onApply: () => void;
  onDiscard: () => void;
  applying?: boolean;
  /** v2: task mode the proposal was generated under */
  taskMode?: TaskMode;
  /** TASK-786 AC1: jump from this proposal to an affected entity. */
  onJumpToEntity?: (entityId: string) => void;
  /** TASK-786 AC3: document revision the proposal was reviewed
   * against; applying after the document moves is refused. */
  baseRevision?: string | null;
}

/**
 * Typed read-only view over a command payload. `Command` is a
 * discriminated union, but these display helpers read cross-variant
 * fields (entity_id, type_id, ...); reading through `unknown` at
 * this single boundary keeps the narrowing honest without casts
 * to `any` at every site.
 */
type CommandView = Record<string, unknown>;

function commandView(command: CommandEnvelope["command"]): CommandView {
  return command && typeof command === "object" ? (command as CommandView) : {};
}

function textOf(value: unknown): string {
  if (value == null) return "";
  return typeof value === "string" ? value : String(value);
}

function listLength(value: unknown): number {
  return Array.isArray(value) ? value.length : 0;
}

/** Estimate risk level from command types present in the batch. */
function estimateRisk(commands: CommandEnvelope[]): "low" | "medium" | "high" {
  const types = commands.map((e) => textOf(commandView(e.command).type));
  if (
    types.some((t) =>
      ["DeleteEntity", "RemoveComponent", "ReparentEntity"].includes(t),
    )
  )
    return "high";
  if (types.some((t) => ["SetComponentField", "RenameEntity"].includes(t)))
    return "medium";
  return "low";
}

/** Estimate surfaces affected by counting entity IDs and type IDs. */
function affectedSurfaces(commands: CommandEnvelope[]): string[] {
  const surfaces = new Set<string>();
  for (const { command } of commands) {
    const c = commandView(command);
    if (c.entity_id) surfaces.add("scene");
    if (c.type_id) surfaces.add("schema");
    if (c.asset_id || c.logical_path) surfaces.add("asset");
    if (c.graph_id) surfaces.add("logic");
    if (c.source_file) surfaces.add("code");
  }
  return Array.from(surfaces);
}

function formatCommand(envelope: CommandEnvelope): string {
  const view = commandView(envelope.command);
  const t = view.type == null ? "Unknown" : textOf(view.type);
  switch (t) {
    case "CreateEntity":
      return `CreateEntity "${view.name}"`;
    case "DeleteEntity":
      return `DeleteEntity ${textOf(view.id).slice(0, 8)}`;
    case "AddComponent":
      return `AddComponent ${view.type_id} → ${textOf(view.entity_id).slice(0, 8)}`;
    case "RemoveComponent":
      return `RemoveComponent ${view.type_id} from ${textOf(view.entity_id).slice(0, 8)}`;
    case "SetComponentField": {
      const fp = textOf(view.field_path);
      const val = JSON.stringify(view.value ?? "");
      return `SetComponentField ${view.type_id}.${fp} = ${val}`;
    }
    case "SetComponentFieldOnMultiple": {
      const fp = textOf(view.field_path);
      const val = JSON.stringify(view.value ?? "");
      const n = listLength(view.entity_ids);
      return `SetComponentFieldOnMultiple ${view.type_id}.${fp} = ${val} (×${n})`;
    }
    case "ReparentEntity":
      return `ReparentEntity ${textOf(view.entity_id).slice(0, 8)}`;
    case "RenameEntity":
      return `RenameEntity → "${textOf(view.new_name)}"`;
    case "Batch":
      return `Batch: ${view.label ?? "nested"} (${listLength(view.commands)} commands)`;
    default:
      return t;
  }
}

export default function ProposalCard({
  rationale,
  model,
  commands,
  validationErrors,
  onApply,
  onDiscard,
  applying = false,
  taskMode,
  onJumpToEntity,
  baseRevision,
}: Props) {
  // Hito 5 followups (v0.77.1): expose data-command-type for tests.
  // When commands have 1 element, use that type; when Batch, use "Batch".
  const commandType =
    commands.length === 1
      ? textOf(commandView(commands[0].command).type)
      : commands.length > 1
        ? "Batch"
        : "";

  // v2: risk + validation impact preview
  const risk = estimateRisk(commands);
  const surfaces = affectedSurfaces(commands);
  const hasValidationErrors = validationErrors.length > 0;

  // TASK-786 AC1: entities this proposal targets (jump-to-object).
  const targetEntityIds = [
    ...new Set(
      commands.flatMap((e) => {
        const c = commandView(e.command);
        const ids: string[] = [];
        if (typeof c.entity_id === "string") ids.push(c.entity_id);
        if (Array.isArray(c.entity_ids)) {
          ids.push(
            ...c.entity_ids.filter(
              (x: unknown): x is string => typeof x === "string",
            ),
          );
        }
        if (
          (c.type === "CreateEntity" || c.type === "DeleteEntity") &&
          typeof c.id === "string"
        ) {
          ids.push(c.id);
        }
        return ids;
      }),
    ),
  ];

  return (
    <div className="proposal-card" data-command-type={commandType}>
      <div className="proposal-header">
        <span className="proposal-rationale">{rationale}</span>
        {model && <span className="proposal-model">{model}</span>}
      </div>

      {/* v2: risk + validation impact preview */}
      {(risk !== "low" || hasValidationErrors) && (
        <div
          className="proposal-impact-preview"
          data-testid="proposal-impact-preview"
        >
          <span
            className={`proposal-risk risk-${risk}`}
            data-testid={`proposal-risk-${risk}`}
            title="Estimated risk level of this proposal"
          >
            {risk === "high"
              ? "⚠ High risk"
              : risk === "medium"
                ? "⚡ Medium risk"
                : "✓ Low risk"}
          </span>
          {surfaces.length > 0 && (
            <span className="proposal-surfaces" data-testid="proposal-surfaces">
              Affects: {surfaces.join(", ")}
            </span>
          )}
          {hasValidationErrors && (
            <span
              className="proposal-validation-warning"
              data-testid="proposal-validation-warning"
              title="Validation errors detected"
            >
              ⚠ {validationErrors.length} validation issue
              {validationErrors.length !== 1 ? "s" : ""}
            </span>
          )}
        </div>
      )}

      <ul className="proposal-commands">
        {commands.map((envelope, i) => (
          <li key={i} className="proposal-command">
            {formatCommand(envelope)}
          </li>
        ))}
      </ul>

      {baseRevision && (
        <p
          className="proposal-base-revision"
          data-testid="proposal-base-revision"
        >
          Reviewed against revision <code>{baseRevision}</code> — if the
          document changes before you apply, this proposal expires without
          writing.
        </p>
      )}

      {onJumpToEntity && targetEntityIds.length > 0 && (
        <div className="proposal-jumps">
          {targetEntityIds.map((entityId) => (
            <button
              key={entityId}
              type="button"
              className="proposal-jump-btn"
              data-testid={`proposal-jump-${entityId}`}
              onClick={() => onJumpToEntity(entityId)}
              title={`Select entity ${entityId} in the editor`}
            >
              Jump to entity {entityId.slice(0, 8)}
            </button>
          ))}
        </div>
      )}

      {validationErrors.length > 0 && (
        <div className="ai-error">
          {validationErrors.map((err, i) => (
            <div key={i}>{err}</div>
          ))}
        </div>
      )}

      <div className="proposal-actions">
        <button
          className="proposal-apply-btn"
          onClick={onApply}
          disabled={applying}
          title="Apply these changes to the scene"
        >
          {applying ? "Applying…" : "Apply"}
        </button>
        <button
          className="proposal-discard-btn"
          onClick={onDiscard}
          disabled={applying}
          title="Discard this proposal"
        >
          Discard
        </button>
      </div>
    </div>
  );
}
