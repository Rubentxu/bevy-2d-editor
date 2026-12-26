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

  console.log(
    `FIELD-VALIDATION NODE PROOF (TASK-540): PASS (${assertions} assertions)`,
  );
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
