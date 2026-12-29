/**
 * TASK-784: pure schema-edit impact computation for the Inspector.
 *
 * `computeSchemaImpact` contrasts the draft fields being edited in
 * SchemaAuthoringPanel with the component values already present on
 * entities in the current scene, so the panel can show — before save —
 * the scope of the change (every entity using the schema) and the
 * exact existing values that would become invalid under the draft.
 *
 * Value judgement mirrors the Rust domain policy
 * (`editor_model::schema::validate_field_value`, TASK-572/784) for the
 * field types the editor supports. Field types this editor cannot
 * represent (Rust `Enum {...}` objects, `ComponentRef` type-id
 * strings, or anything else) are reported as unsupported: their
 * existing values are *not* judged, and the panel keeps those field
 * definitions verbatim instead of deleting or rewriting them (AC3).
 *
 * This module is DOM-free so it runs under the shared Node proof
 * harness (`fieldValidation.test.ts`, TASK-784 section).
 */

export const SUPPORTED_FIELD_TYPES = [
  "String",
  "F32",
  "Bool",
  "Vec2",
  "Color",
  "Anchor",
  "AssetReference",
] as const;

export type SupportedFieldType = (typeof SUPPORTED_FIELD_TYPES)[number];

export interface DraftFieldLike {
  name: string;
  /** Raw `field_type` JSON value (supported name, `{"variants":[...]}` object, type-id string, …). */
  field_type: unknown;
  default: unknown;
  constraints: Array<{ type: string; value?: number }>;
}

export interface AffectedInstance {
  entityId: string;
  entityName: string;
  /** Component `values` object of this instance (top-level field keys). */
  values: Record<string, unknown>;
}

export interface InvalidExistingValue {
  entityId: string;
  entityName: string;
  fieldName: string;
  value: unknown;
  reason: string;
}

export interface RemovedFieldImpact {
  fieldName: string;
  /** `"Name (id)"` labels of entities still carrying a value for the field. */
  entityLabels: string[];
}

export interface UnsupportedFieldImpact {
  fieldName: string;
  /** Human-readable raw type, e.g. `Enum(idle|run)` or `ComponentRef(game.Enemy)`. */
  rawTypeLabel: string;
}

export interface SchemaImpact {
  /** Entities in the current scene carrying this schema's component. */
  scopeEntities: Array<{ entityId: string; entityName: string }>;
  /** Existing values that fail the draft field type/constraints. */
  invalidValues: InvalidExistingValue[];
  /** Baseline fields absent from the draft (values preserved as unknown data). */
  removedFields: RemovedFieldImpact[];
  /** Draft fields whose type this editor cannot edit (kept verbatim). */
  unsupportedFields: UnsupportedFieldImpact[];
  /** Draft field names with no baseline counterpart. */
  addedFields: string[];
}

/** Supported editor name for a raw `field_type`, or `null` when unsupported. */
export function supportedFieldTypeName(
  raw: unknown,
): SupportedFieldType | null {
  if (typeof raw !== "string") return null;
  return (SUPPORTED_FIELD_TYPES as readonly string[]).includes(raw)
    ? (raw as SupportedFieldType)
    : null;
}

/**
 * Short diagnostic label for an unsupported raw `field_type`:
 * `Enum(a|b)` for variant objects (both envelopes), `ComponentRef(x)`
 * for dotted type-id strings, otherwise the JSON form.
 */
export function describeRawFieldType(raw: unknown): string {
  if (raw !== null && typeof raw === "object" && !Array.isArray(raw)) {
    const obj = raw as Record<string, unknown>;
    const variantsOf = (value: unknown): string[] | null => {
      if (value === null || typeof value !== "object" || Array.isArray(value)) {
        return null;
      }
      const list = (value as Record<string, unknown>).variants;
      return Array.isArray(list) && list.every((v) => typeof v === "string")
        ? (list as string[])
        : null;
    };
    const variants = variantsOf(obj) ?? variantsOf(obj.Enum);
    if (variants) return `Enum(${variants.join("|")})`;
    return JSON.stringify(raw);
  }
  if (typeof raw === "string" && raw.includes(".")) {
    return `ComponentRef(${raw})`;
  }
  return JSON.stringify(raw) ?? String(raw);
}

function describeValue(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  if (Array.isArray(value)) return "array";
  if (typeof value === "object") return "object";
  return `${typeof value} ${JSON.stringify(value)}`;
}

function numberProblem(
  constraints: DraftFieldLike["constraints"],
  value: unknown,
): string | null {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return `expected a number, got ${describeValue(value)}`;
  }
  for (const constraint of constraints) {
    if (constraint.type === "Min" && typeof constraint.value === "number") {
      if (value < constraint.value) {
        return `expected a number >= ${constraint.value}, got number ${value}`;
      }
    }
    if (constraint.type === "Max" && typeof constraint.value === "number") {
      if (value > constraint.value) {
        return `expected a number <= ${constraint.value}, got number ${value}`;
      }
    }
  }
  return null;
}

function objectChannelsProblem(
  constraints: DraftFieldLike["constraints"],
  value: unknown,
  channels: readonly string[],
): string | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return `expected an object with numeric ${channels.join("/")} channels, got ${describeValue(value)}`;
  }
  const obj = value as Record<string, unknown>;
  for (const channel of channels) {
    if (channel in obj) {
      const problem = numberProblem(constraints, obj[channel]);
      if (problem) return problem;
    }
  }
  return null;
}

export type FieldValueVerdict =
  | { status: "ok" }
  | { status: "invalid"; reason: string }
  | { status: "unsupported"; rawTypeLabel: string };

/**
 * Mirror of Rust `validate_field_value` for one whole-field value
 * against a draft field. Unsupported raw types are never judged.
 */
export function validateValueForDraftField(
  field: DraftFieldLike,
  value: unknown,
): FieldValueVerdict {
  const type = supportedFieldTypeName(field.field_type);
  if (!type) {
    return {
      status: "unsupported",
      rawTypeLabel: describeRawFieldType(field.field_type),
    };
  }
  let problem: string | null = null;
  switch (type) {
    case "F32":
      problem = numberProblem(field.constraints, value);
      break;
    case "Bool":
      problem =
        typeof value === "boolean"
          ? null
          : `expected a boolean, got ${describeValue(value)}`;
      break;
    case "String":
    case "AssetReference":
    case "Anchor":
      if (typeof value !== "string") {
        problem = `expected a string, got ${describeValue(value)}`;
      } else if (
        field.constraints.some((c) => c.type === "NonEmpty") &&
        value.trim() === ""
      ) {
        problem = `expected a non-empty string, got string ${JSON.stringify(value)}`;
      }
      break;
    case "Vec2":
      problem = objectChannelsProblem(field.constraints, value, ["x", "y"]);
      break;
    case "Color":
      problem = objectChannelsProblem(field.constraints, value, [
        "r",
        "g",
        "b",
        "a",
      ]);
      break;
  }
  return problem ? { status: "invalid", reason: problem } : { status: "ok" };
}

/** `"Name (id)"` label used consistently in scope/impact lists. */
export function entityLabel(entityId: string, entityName: string): string {
  return entityName ? `${entityName} (${entityId})` : entityId;
}

/**
 * Contrast baseline (loaded) fields with the current draft over the
 * entities that already carry this component. Pure: same inputs give
 * the same impact, so the panel recomputes it live while editing.
 */
export function computeSchemaImpact(
  baselineFields: readonly DraftFieldLike[],
  draftFields: readonly DraftFieldLike[],
  instances: readonly AffectedInstance[],
): SchemaImpact {
  const draftNames = new Set(draftFields.map((f) => f.name));
  const baselineNames = new Set(baselineFields.map((f) => f.name));

  const removedFields: RemovedFieldImpact[] = [];
  for (const baseline of baselineFields) {
    if (draftNames.has(baseline.name)) continue;
    const entityLabels = instances
      .filter((inst) => baseline.name in inst.values)
      .map((inst) => entityLabel(inst.entityId, inst.entityName));
    removedFields.push({ fieldName: baseline.name, entityLabels });
  }

  const addedFields = draftFields
    .filter((f) => !baselineNames.has(f.name))
    .map((f) => f.name);

  const unsupportedFields: UnsupportedFieldImpact[] = [];
  const invalidValues: InvalidExistingValue[] = [];
  for (const draft of draftFields) {
    const verdictType = supportedFieldTypeName(draft.field_type);
    if (!verdictType) {
      unsupportedFields.push({
        fieldName: draft.name,
        rawTypeLabel: describeRawFieldType(draft.field_type),
      });
      continue;
    }
    for (const inst of instances) {
      if (!(draft.name in inst.values)) continue;
      const verdict = validateValueForDraftField(
        draft,
        inst.values[draft.name],
      );
      if (verdict.status === "invalid") {
        invalidValues.push({
          entityId: inst.entityId,
          entityName: inst.entityName,
          fieldName: draft.name,
          value: inst.values[draft.name],
          reason: verdict.reason,
        });
      }
    }
  }

  return {
    scopeEntities: instances.map((inst) => ({
      entityId: inst.entityId,
      entityName: inst.entityName,
    })),
    invalidValues,
    removedFields,
    unsupportedFields,
    addedFields,
  };
}

/** Top-level schema keys the panel manages itself (everything else is preserved verbatim). */
export const MANAGED_SCHEMA_KEYS = new Set([
  "type_id",
  "display_name",
  "exports_to_bevy",
  "fields",
  "kind",
  "bound_scene_asset_ref",
  "auto_spawn",
  "source_location",
  "apply_back",
]);

/**
 * Unknown top-level keys of a loaded schema revision (e.g. the
 * `version` shipped schema files carry, or future keys), kept so a
 * save after editing one field does not silently delete them (AC3).
 */
export function preservedSchemaExtras(
  raw: Record<string, unknown> | null | undefined,
): Record<string, unknown> {
  if (!raw) return {};
  const extras: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(raw)) {
    if (!MANAGED_SCHEMA_KEYS.has(key)) extras[key] = value;
  }
  return extras;
}
