/**
 * Headless node proof for the unified multi-select projection
 * (TASK-474). Compiled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`).
 *
 * What is real: `buildMultiSelectProjection` and
 * `resolveMultiEditDestinations` from ./multiSelectProjection — the
 * exact functions `useMultiSelectSummary`/`useMultiSelectProjection`
 * and the inspector rows derive from, and the destination rule
 * `handleSetFieldOnMultiple` dispatches with.
 *
 * Scenarios (TASK-474 ACs):
 * - AC1: AB and BA produce identical fields and counts (selection-order
 *   independence), including the synthetic A={x:1} / B={x:1,y:2} case
 *   where the pre-fix summary answered [] for AB and ["y"] for BA.
 * - AC1: an absent key is `unavailable`, distinct from explicit null
 *   (homogeneous-null and mixed-null cases), in both orders.
 * - AC2: header counts entities (not types) in "N share T"; timings
 *   measured and printed for 1 / 100 / 1000 selected entities.
 * - AC3 (destination half): resolver returns document-order,
 *   deduplicated destinations owning the component AND the field key;
 *   editing one Vec2 axis leaves the other axis values untouched in
 *   the projection inputs (per-axis dispatch is covered by Playwright).
 */

import {
  buildMultiSelectProjection,
  resolveMultiEditDestinations,
  type MultiSceneLike,
} from "./multiSelectProjection";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

// ── fixtures ────────────────────────────────────────────────────────────

function ent(
  id: string,
  values: Record<string, unknown>,
): MultiSceneLike["entities"][number] {
  return { id, components: [{ type_id: "T", values }] };
}

function sceneOf(...entities: MultiSceneLike["entities"]): MultiSceneLike {
  return { entities };
}

function fieldStates(p: ReturnType<typeof buildMultiSelectProjection>) {
  if (!p) throw new Error("expected a projection");
  return p.types.flatMap(({ typeId, fields }) =>
    fields.map((f) => `${typeId}.${f.fieldPath}:${f.state}`),
  );
}

// ── AC1: AB == BA (synthetic case from the R9 annex) ────────────────────

function proofOrderIndependence(): void {
  const A = ent("a", { x: 1 });
  const B = ent("b", { x: 1, y: 2 });
  const scene = sceneOf(A, B);
  const ab = buildMultiSelectProjection(scene, new Set(["a", "b"]));
  const ba = buildMultiSelectProjection(scene, new Set(["b", "a"]));
  eq(fieldStates(ab), ["T.x:homogeneous", "T.y:unavailable"], "AB fields");
  eq(
    fieldStates(ba),
    ["T.x:homogeneous", "T.y:unavailable"],
    "BA fields identical to AB",
  );
  eq(ab?.allMixedPaths, [], "AB mixed paths");
  eq(ba?.allMixedPaths, ab?.allMixedPaths, "BA mixed paths identical");
  eq(ba?.headerLabel, ab?.headerLabel, "BA header identical to AB");
  eq(
    ab?.headerLabel,
    "2 entities · 2 share T · 1 unavailable field",
    "header counts entities in 'N share T' and appends unavailable count",
  );
  eq(ab?.types[0].fields[1].presentCount, 1, "y present on 1 of 2");
  eq(ab?.types[0].fields[1].absentCount, 1, "y absent on 1 of 2");
}

// ── AC1: absent != null ─────────────────────────────────────────────────

function proofAbsentVsNull(): void {
  const N = ent("n", { x: null });
  const E = ent("e", {});
  const scene = sceneOf(N, E);
  for (const order of [
    ["n", "e"],
    ["e", "n"],
  ] as const) {
    const p = buildMultiSelectProjection(scene, new Set(order));
    eq(
      fieldStates(p),
      [`T.x:unavailable`],
      `absent vs null (${order.join("")}) is unavailable`,
    );
    eq(
      p?.hasMixedFields,
      false,
      `absent vs null (${order.join("")}) is not mixed`,
    );
    eq(
      p?.hasUnavailableFields,
      true,
      `absent vs null (${order.join("")}) flagged unavailable`,
    );
  }

  const one = ent("one", { x: 1 });
  const mixedNull = buildMultiSelectProjection(
    sceneOf(N, one),
    new Set(["n", "one"]),
  );
  eq(
    fieldStates(mixedNull),
    ["T.x:mixed"],
    "explicit null vs 1 is mixed (both present)",
  );

  const bothNull = buildMultiSelectProjection(
    sceneOf(N, ent("n2", { x: null })),
    new Set(["n", "n2"]),
  );
  eq(fieldStates(bothNull), ["T.x:homogeneous"], "null vs null is homogeneous");
  eq(
    bothNull?.types[0].fields[0].value,
    null,
    "homogeneous null keeps value null",
  );
}

// ── AC1/AC2: header separates entity count from type count ─────────────

function proofHeaderCounts(): void {
  const mk = (id: string) =>
    ({
      id,
      components: [
        { type_id: "T1", values: { x: 1 } },
        { type_id: "T2", values: { y: 2 } },
      ],
    }) as MultiSceneLike["entities"][number];
  const p = buildMultiSelectProjection(
    sceneOf(mk("a"), mk("b")),
    new Set(["a", "b"]),
  );
  eq(
    p?.headerLabel,
    "2 entities · 2 share T1 · 2 shared components",
    "header: 2 entities share T1, 2 shared components",
  );
  eq(p?.sharedComponentCount, 2, "sharedComponentCount is a type count");
  eq(p?.entityCount, 2, "entityCount is an entity count");
}

// ── AC2: scale 1 / 100 / 1000 (counts asserted, timings printed) ────────

function proofScale(): void {
  for (const n of [1, 2, 100, 1000]) {
    const entities = Array.from({ length: n }, (_, i) =>
      ent(`e${i}`, { x: i % 2, y: 1, z: { x: i, y: 0 } }),
    );
    // One extra entity sometimes missing a key, for n >= 2.
    if (n >= 2) {
      const last = entities[n - 1];
      entities[n - 1] = {
        id: last.id,
        components: [{ type_id: "T", values: { x: 999, y: 1 } }],
      };
    }
    const scene = sceneOf(...entities);
    const t0 = performance.now();
    const p = buildMultiSelectProjection(
      scene,
      new Set(entities.map((e) => e.id)),
    );
    const ms = performance.now() - t0;
    console.log(`TIMING n=${n}: ${ms.toFixed(2)}ms`);
    if (n < 2) {
      eq(p, null, `n=${n}: below multi-select threshold -> null`);
      continue;
    }
    eq(p?.entityCount, n, `n=${n}: entityCount`);
    eq(
      fieldStates(p),
      ["T.x:mixed", "T.y:homogeneous", "T.z:unavailable"],
      `n=${n}: field states (z absent only on the last entity)`,
    );
    eq(p?.allMixedPaths, ["T.x"], `n=${n}: mixed paths`);
    eq(p?.allUnavailablePaths, ["T.z"], `n=${n}: unavailable paths`);
    check(
      ms < 5000,
      `n=${n}: projection under 5s (measured ${ms.toFixed(2)}ms)`,
    );
  }
}

// ── AC3 destination half: resolver order/dedupe/exclusions ──────────────

function proofDestinations(): void {
  // Document order: e2, e1, e3, e4. The TASK-475 agreed example.
  const e2 = ent("e2", { translation: { x: 2, y: 1 }, rotation: 0 });
  const e1 = ent("e1", { translation: { x: 1, y: 9 }, rotation: 0 });
  const e3 = ent("e3", { rotation: 1 });
  const e4 = {
    id: "e4",
    components: [{ type_id: "Other", values: { rotation: 5 } }],
  } as MultiSceneLike["entities"][number];
  const entities = [e2, e1, e3, e4];
  const request = ["e1", "e2", "e3", "e4", "e1"];

  eq(
    resolveMultiEditDestinations(entities, request, "T", "translation.x"),
    ["e2", "e1"],
    "translation.x -> document order, deduped, field-absent and component-less excluded",
  );
  eq(
    resolveMultiEditDestinations(entities, request, "T", "rotation"),
    ["e2", "e1", "e3"],
    "rotation -> all component owners carrying the key, document order",
  );
  eq(
    resolveMultiEditDestinations(entities, ["e4"], "T", "rotation"),
    [],
    "no component owner -> no destinations",
  );
  eq(
    resolveMultiEditDestinations(entities, [], "T", "rotation"),
    [],
    "empty request -> no destinations",
  );

  // Per-axis preservation premise: the projection reports translation
  // mixed with both axes' values intact per entity (the handler then
  // dispatches only the edited axis path).
  const p = buildMultiSelectProjection(sceneOf(e2, e1), new Set(["e1", "e2"]));
  const translation = p?.types[0].fields.find(
    (f) => f.fieldPath === "translation",
  );
  eq(translation?.state, "mixed", "translation mixed across e1/e2");
  eq(
    translation?.valuesAcross,
    [
      { x: 2, y: 1 },
      { x: 1, y: 9 },
    ],
    "valuesAcross in document order with both axes intact",
  );
}

// ── runner ──────────────────────────────────────────────────────────────

function main(): void {
  proofOrderIndependence();
  proofAbsentVsNull();
  proofHeaderCounts();
  proofScale();
  proofDestinations();
  console.log(
    `MULTISELECT-PROJECTION NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main();
