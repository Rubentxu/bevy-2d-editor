/**
 * TASK-540 headless matrix proof for Inspector field validation.
 *
 * Compiled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile all`),
 * same harness as the other frontend node proofs.
 * Exercises the exact pure helpers ComponentEditor commits through:
 * numeric parsing (empty vs non-numeric), color clamping to the
 * declared [0,1] range, the scale > 0 domain rule, and the
 * empty-entity-name rule.
 */

import {
  clampColorChannel,
  draftNumberProblem,
  isEmptyEntityName,
  isValidScaleAxis,
  parseDraftNumber,
} from "./fieldValidation";
import {
  computeSchemaImpact,
  describeRawFieldType,
  preservedSchemaExtras,
  supportedFieldTypeName,
  validateValueForDraftField,
} from "./schemaImpact";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ───────
let assertions = 0;
function check(label: string, condition: boolean): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}
function eq(label: string, actual: unknown, expected: unknown): void {
  assertions += 1;
  if (!Object.is(actual, expected)) {
    throw new Error(
      `assertion failed: ${label}: expected ${String(expected)}, got ${String(actual)}`,
    );
  }
}

async function main(): Promise<void> {
  // ── parseDraftNumber: valid numerics ─────────────────────────────────
  eq("integer", parseDraftNumber("42"), 42);
  eq("negative", parseDraftNumber("-2"), -2);
  eq("decimal with spaces", parseDraftNumber(" 3.5 "), 3.5);
  eq("exponent", parseDraftNumber("1e3"), 1000);
  eq("zero", parseDraftNumber("0"), 0);
  eq("leading dot", parseDraftNumber(".5"), 0.5);

  // ── parseDraftNumber: empty and non-numeric never become 0 ───────────
  eq("empty string", parseDraftNumber(""), null);
  eq("whitespace only", parseDraftNumber("   "), null);
  eq("letters abc", parseDraftNumber("abc"), null);
  eq("trailing junk", parseDraftNumber("12a"), null);
  eq("Infinity is not finite", parseDraftNumber("Infinity"), null);
  eq("exponent overflow", parseDraftNumber("1e999"), null);

  // ── draftNumberProblem classification ────────────────────────────────
  eq("problem empty", draftNumberProblem(""), "empty");
  eq("problem whitespace", draftNumberProblem("  "), "empty");
  eq("problem non-numeric", draftNumberProblem("abc"), "non-numeric");
  eq("problem Infinity", draftNumberProblem("Infinity"), "non-numeric");
  eq("problem none for 42", draftNumberProblem("42"), null);
  eq("problem none for -2", draftNumberProblem("-2"), null);

  // ── color channels clamp to the declared [0, 1] range ────────────────
  eq("clamp above max (r=5 audit case)", clampColorChannel(5), 1);
  eq("clamp below min", clampColorChannel(-0.5), 0);
  eq("clamp keeps in-range", clampColorChannel(0.25), 0.25);
  eq("clamp keeps min bound", clampColorChannel(0), 0);
  eq("clamp keeps max bound", clampColorChannel(1), 1);

  // ── scale axes must be > 0; translation has no such rule ─────────────
  check("scale -2 invalid (audit case)", !isValidScaleAxis(-2));
  check("scale 0 invalid", !isValidScaleAxis(0));
  check("scale -0.001 invalid", !isValidScaleAxis(-0.001));
  check("scale 1 valid", isValidScaleAxis(1));
  check("scale tiny positive valid", isValidScaleAxis(0.001));
  check("scale NaN invalid", !isValidScaleAxis(Number.NaN));
  check("scale Infinity invalid", !isValidScaleAxis(Number.POSITIVE_INFINITY));

  // ── entity name: empty after trim is invalid ─────────────────────────
  check("empty name invalid", isEmptyEntityName(""));
  check("whitespace name invalid", isEmptyEntityName("   "));
  check("normal name valid", !isEmptyEntityName("SeedHero"));
  check("name with spaces valid", !isEmptyEntityName(" My Hero "));

  // ── TASK-784 (AC1/AC2/AC3): schema-edit impact over existing values ──
  // Baseline: game.PlayerHealth { hp: F32 Min0 Max200 default 100,
  // label: String default "hero", mode: Enum(idle|run) }.
  const baseline = [
    {
      name: "hp",
      field_type: "F32" as unknown,
      default: 100,
      constraints: [
        { type: "Min", value: 0 },
        { type: "Max", value: 200 },
      ],
    },
    {
      name: "label",
      field_type: "String" as unknown,
      default: "hero",
      constraints: [] as Array<{ type: string; value?: number }>,
    },
    {
      name: "mode",
      field_type: { variants: ["idle", "run"] } as unknown,
      default: "idle",
      constraints: [] as Array<{ type: string; value?: number }>,
    },
  ];
  const instances = [
    {
      entityId: "ent-a",
      entityName: "Hero",
      values: { hp: 80, label: "hero", mode: "run", future_key: 1 },
    },
    {
      entityId: "ent-b",
      entityName: "Boss",
      values: { hp: 150, label: "boss", mode: "idle" },
    },
  ];

  // AC2 parity helper: declared names supported, raw shapes described.
  eq("supported F32", supportedFieldTypeName("F32"), "F32");
  eq("unsupported Quaternion", supportedFieldTypeName("Quaternion"), null);
  eq(
    "unsupported Enum object",
    supportedFieldTypeName({ variants: ["idle"] }),
    null,
  );
  eq(
    "describe Enum bare envelope",
    describeRawFieldType({ variants: ["idle", "run"] }),
    "Enum(idle|run)",
  );
  eq(
    "describe Enum legacy envelope",
    describeRawFieldType({ Enum: { variants: ["jump"] } }),
    "Enum(jump)",
  );
  eq(
    "describe ComponentRef string",
    describeRawFieldType("game.Enemy"),
    "ComponentRef(game.Enemy)",
  );

  // Unchanged draft: scope lists both entities, nothing invalid, the
  // Enum field is reported unsupported (never judged, AC3).
  const unchanged = computeSchemaImpact(baseline, baseline, instances);
  eq("scope counts both entities", unchanged.scopeEntities.length, 2);
  eq("unchanged draft invalidates nothing", unchanged.invalidValues.length, 0);
  eq("unchanged draft removes nothing", unchanged.removedFields.length, 0);
  check(
    "Enum field reported unsupported",
    unchanged.unsupportedFields.some(
      (f) => f.fieldName === "mode" && f.rawTypeLabel === "Enum(idle|run)",
    ),
  );

  // AC1: tightening Max 200 -> 100 invalidates Boss hp=150 only, with
  // the exact entity/field/value/reason the panel must show.
  const tightened = baseline.map((f) =>
    f.name === "hp"
      ? {
          ...f,
          constraints: [
            { type: "Min", value: 0 },
            { type: "Max", value: 100 },
          ],
        }
      : f,
  );
  const tightImpact = computeSchemaImpact(baseline, tightened, instances);
  eq(
    "tightened Max invalidates one value",
    tightImpact.invalidValues.length,
    1,
  );
  eq("invalid entity is Boss", tightImpact.invalidValues[0].entityId, "ent-b");
  eq("invalid field is hp", tightImpact.invalidValues[0].fieldName, "hp");
  eq("invalid value is 150", tightImpact.invalidValues[0].value, 150);
  check(
    "reason names the bound",
    tightImpact.invalidValues[0].reason.includes("<= 100"),
  );

  // AC1/AC3: changing hp to String invalidates both numeric values;
  // removing label reports preserved values instead of deleting them.
  const typeChangedAndRemoved = [
    {
      name: "hp",
      field_type: "String" as unknown,
      default: "",
      constraints: [] as Array<{ type: string; value?: number }>,
    },
    baseline[2],
  ];
  const changedImpact = computeSchemaImpact(
    baseline,
    typeChangedAndRemoved,
    instances,
  );
  eq(
    "type change invalidates both hp values",
    changedImpact.invalidValues.length,
    2,
  );
  check(
    "reason expects a string",
    changedImpact.invalidValues[0].reason.includes("expected a string"),
  );
  eq("one removed field", changedImpact.removedFields.length, 1);
  eq(
    "removed field is label",
    changedImpact.removedFields[0].fieldName,
    "label",
  );
  eq(
    "removed values stay accounted on both entities",
    changedImpact.removedFields[0].entityLabels.length,
    2,
  );
  check(
    "removed entities labelled with ids",
    changedImpact.removedFields[0].entityLabels[0].includes("ent-a"),
  );

  // AC2: draft-default gate mirrors Rust (F32 default "fast" invalid;
  // null default is "no default declared" and never judged here).
  const badDefault = validateValueForDraftField(
    { name: "speed", field_type: "F32", default: "fast", constraints: [] },
    "fast",
  );
  check(
    "F32 string default invalid",
    badDefault.status === "invalid" &&
      badDefault.reason.includes("expected a number"),
  );
  const goodDefault = validateValueForDraftField(
    { name: "speed", field_type: "F32", default: 5, constraints: [] },
    5,
  );
  eq("F32 numeric default ok", goodDefault.status, "ok");
  const enumValue = validateValueForDraftField(
    {
      name: "mode",
      field_type: { variants: ["idle"] },
      default: "idle",
      constraints: [],
    },
    "anything",
  );
  eq("Enum values never judged in panel", enumValue.status, "unsupported");

  // AC3: unknown top-level schema keys survive an edit-save cycle.
  const extras = preservedSchemaExtras({
    version: "0.1",
    future_top: { x: 1 },
    type_id: "game.Old",
    fields: [],
    kind: "simple",
  });
  eq("version preserved", extras.version, "0.1");
  check("future key preserved", (extras.future_top as { x: number }).x === 1);
  check(
    "managed keys excluded",
    !("type_id" in extras) && !("fields" in extras),
  );

  console.log(
    `FIELD-VALIDATION NODE PROOF (TASK-540+TASK-784): PASS (${assertions} assertions)`,
  );
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
