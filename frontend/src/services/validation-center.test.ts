/**
 * Headless node proof for the discriminated validation observation
 * (TASK-675). Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`), same harness
 * as `bridge-call.test.ts`.
 *
 * What is real: `decodeDiagnosticList`, `mapSpriteDiagnostics`,
 * `fetchSpriteIssues`, and the unified aggregator
 * (`getAllValidationIssuesResult` / legacy `getAllValidationIssues`)
 * over fake bridge exports with Rust-like wire shapes (JSON strings,
 * missing bindings). What is simulated: the bridge exports
 * themselves (in-memory registry, same seam as bridge-call.test.ts).
 *
 * Matrix:
 * - decoder: corrupt JSON / non-array payloads are `invalid`, a
 *   null payload is `absent`, a valid empty list is `available`
 *   with no items — a corrupt payload is never again an empty list
 * - sprite fetch: corrupt getter → `invalid` (not available []),
 *   valid empty getters → `available` [], missing getters → `absent`
 * - aggregator: one pass calls each sprite getter exactly once and
 *   returns the sprite slice discriminated; a corrupt sprite slice
 *   stays `invalid` beside available primary issues; the legacy
 *   flat list stays lenient for secondaries but still throws on a
 *   primary failure (TASK-343), without draining the schema queue
 * - TASK-701 per-source: override/dirty failures are reported as
 *   their own `invalid`/`absent` slices (never catch→[]), a valid
 *   `[]` is `available` for exactly that source, every source
 *   carries a generation that grows per pass, and a primary
 *   failure still carries the secondary observations of the pass
 */

import { getEngineBridge } from "../engine-bridge";
import { __resetEditorGatewayForTests } from "./EditorGateway";
import {
  decodeDiagnosticList,
  fetchSpriteIssues,
  formatValidationDiagnosticCopy,
  getAllValidationIssues,
  getAllValidationIssuesResult,
  getValidationIssues,
  mapSpriteDiagnostics,
  registerSchemaIssue,
  resolveValidationIssueTarget,
  type ValidationIssue,
} from "./validation-center";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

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

// ── fake bridge registry (same seam as bridge-call.test.ts) ─────────

const registry = getEngineBridge() as unknown as Record<string, unknown>;
const globals = globalThis as unknown as Record<string, unknown>;

function stubEngine(): void {
  // `readBridge()` returns null without a `window` global (Node), so
  // stub the minimal global the gateway checks; the readiness signal
  // resolves `waitForEngine()` immediately.
  if (typeof globals["window"] === "undefined") {
    globals["window"] = globals;
  }
  globals["__bevyEngineStarted"] = true;
  __resetEditorGatewayForTests();
}

function installBridge(fakes: Record<string, unknown>): void {
  for (const name of [
    "get_validation_issues_wasm",
    "get_resync_reports",
    "list_scenes_extended",
    "get_sprite_image_diagnostics",
    "get_sprite_material_diagnostics",
    "get_texture_profile_diagnostics",
  ]) {
    if (name in fakes) registry[name] = fakes[name];
    else delete registry[name];
  }
  stubEngine();
}

// ── shared decoder ───────────────────────────────────────────────────

function proofDecoder(): void {
  const empty = decodeDiagnosticList("[]");
  check(
    empty.status === "available" && empty.items.length === 0,
    "decoder: valid empty list is available with no items",
  );

  const corrupt = decodeDiagnosticList("not-json{");
  check(
    corrupt.status === "invalid",
    "decoder: corrupt JSON is invalid, not an empty list",
  );

  const nonArray = decodeDiagnosticList('{"asset":"a.png"}');
  check(
    nonArray.status === "invalid",
    "decoder: non-array JSON payload is invalid",
  );

  const nonArrayObject = decodeDiagnosticList({ asset: "a.png" });
  check(
    nonArrayObject.status === "invalid",
    "decoder: already-parsed non-array payload is invalid",
  );

  eq(
    decodeDiagnosticList(null).status,
    "absent",
    "decoder: null payload is absent",
  );
  eq(
    decodeDiagnosticList(undefined).status,
    "absent",
    "decoder: undefined payload is absent",
  );

  const parsed = decodeDiagnosticList([
    { asset: "a.png" },
    42,
    null,
    { asset: "b.png" },
  ]);
  check(
    parsed.status === "available" && parsed.items.length === 2,
    "decoder: already-parsed array is available, non-objects dropped",
  );
}

// ── sprite mapping + fetch ───────────────────────────────────────────

const SPRITE_IMAGE_PAYLOAD = JSON.stringify([
  { asset: "hero.png", error: "missing from catalog" },
]);
const EMPTY_LIST = "[]";

function proofMapper(): void {
  const issues = mapSpriteDiagnostics(
    [{ asset: "hero.png", error: "missing" }],
    [{ entity: "entity e1", preset: "glow", error: "not applied" }],
    [
      { applied: true, asset: "ok.png", profile: "p", reason: "" },
      { asset: "tex.png", profile: "p", reason: "source_changed" },
    ],
  );
  eq(
    issues.map((i) => i.id),
    [
      "sprite-image-hero.png",
      "sprite-material-entity e1-glow",
      "texture-profile-tex.png-source_changed",
    ],
    "mapper: image/material/texture diagnostics map to stable ids, applied skipped",
  );
}

async function proofFetchSpriteIssues(): Promise<void> {
  installBridge({
    get_sprite_image_diagnostics: () => "not-json{",
    get_sprite_material_diagnostics: () => EMPTY_LIST,
    get_texture_profile_diagnostics: () => EMPTY_LIST,
  });
  const corrupt = await fetchSpriteIssues();
  check(
    corrupt.status === "invalid" &&
      corrupt.error.includes("get_sprite_image_diagnostics"),
    "sprite fetch: corrupt payload is invalid (never available []), naming the getter",
  );

  installBridge({
    get_sprite_image_diagnostics: () => EMPTY_LIST,
    get_sprite_material_diagnostics: () => EMPTY_LIST,
    get_texture_profile_diagnostics: () => EMPTY_LIST,
  });
  const empty = await fetchSpriteIssues();
  check(
    empty.status === "available" && empty.issues.length === 0,
    "sprite fetch: valid empty lists are available with no issues",
  );

  installBridge({
    get_sprite_image_diagnostics: () => SPRITE_IMAGE_PAYLOAD,
    get_sprite_material_diagnostics: () => EMPTY_LIST,
    get_texture_profile_diagnostics: () => EMPTY_LIST,
  });
  const valid = await fetchSpriteIssues();
  check(
    valid.status === "available" &&
      valid.issues.length === 1 &&
      valid.issues[0].id === "sprite-image-hero.png",
    "sprite fetch: valid payload maps to its issue",
  );

  installBridge({});
  const absent = await fetchSpriteIssues();
  check(
    absent.status === "absent",
    "sprite fetch: missing getters are absent, not available []",
  );
}

// ── unified aggregator ───────────────────────────────────────────────

const WASM_ONE_ISSUE = JSON.stringify([
  {
    id: "w1",
    severity: "error",
    category: "catalog",
    code: "wasm_code",
    message: "wasm says no",
  },
]);

function countingBridge(
  counts: Record<string, number>,
): Record<string, unknown> {
  const counted = (name: string, payload: string) => () => {
    counts[name] = (counts[name] ?? 0) + 1;
    return payload;
  };
  return {
    get_validation_issues_wasm: counted(
      "get_validation_issues_wasm",
      WASM_ONE_ISSUE,
    ),
    get_resync_reports: counted("get_resync_reports", EMPTY_LIST),
    list_scenes_extended: counted("list_scenes_extended", EMPTY_LIST),
    get_sprite_image_diagnostics: counted(
      "get_sprite_image_diagnostics",
      SPRITE_IMAGE_PAYLOAD,
    ),
    get_sprite_material_diagnostics: counted(
      "get_sprite_material_diagnostics",
      EMPTY_LIST,
    ),
    get_texture_profile_diagnostics: counted(
      "get_texture_profile_diagnostics",
      EMPTY_LIST,
    ),
  };
}

async function proofAggregatorSinglePass(): Promise<void> {
  const counts: Record<string, number> = {};
  installBridge(countingBridge(counts));

  const result = await getAllValidationIssuesResult();
  check(result.status === "available", "aggregator: one pass is available");
  if (result.status !== "available") return;
  eq(
    result.issues.map((i) => i.id),
    ["w1"],
    "aggregator: non-sprite issues exclude the sprite slice",
  );
  check(
    result.sprite.status === "available" &&
      result.sprite.issues[0]?.id === "sprite-image-hero.png",
    "aggregator: sprite slice rides the same pass, discriminated",
  );
  check(
    Number.isFinite(result.observedAt) && result.observedAt > 0,
    "aggregator: observedAt is stamped",
  );
  eq(
    counts["get_sprite_image_diagnostics"],
    1,
    "aggregator: sprite image getter queried exactly once (single initial query)",
  );
  eq(
    counts["get_sprite_material_diagnostics"],
    1,
    "aggregator: sprite material getter queried exactly once",
  );
  eq(
    counts["get_texture_profile_diagnostics"],
    1,
    "aggregator: texture getter queried exactly once",
  );
  eq(
    counts["get_validation_issues_wasm"],
    1,
    "aggregator: wasm validation queried exactly once",
  );

  // Legacy consumers keep working through the same aggregator.
  const legacy = await getValidationIssues();
  eq(
    legacy.map((i) => i.id).sort(),
    ["sprite-image-hero.png", "w1"],
    "legacy getValidationIssues: still returns the merged flat list",
  );
}

async function proofAggregatorSpriteCorruptStaysInvalid(): Promise<void> {
  installBridge({
    ...countingBridge({}),
    get_sprite_image_diagnostics: () => "corrupt{",
  });
  const result = await getAllValidationIssuesResult();
  check(
    result.status === "available",
    "aggregator sprite-corrupt: primary issues still available",
  );
  if (result.status !== "available") return;
  check(
    result.sprite.status === "invalid",
    "aggregator sprite-corrupt: sprite slice is invalid, not silently empty",
  );
  eq(
    result.issues.map((i) => i.id),
    ["w1"],
    "aggregator sprite-corrupt: primary issue kept",
  );

  // Legacy flat list: secondary mirror stays lenient ([] sprite slice).
  const legacy = await getAllValidationIssues();
  eq(
    legacy.map((i) => i.id),
    ["w1"],
    "legacy getAllValidationIssues: sprite failure drops only the sprite slice",
  );
}

async function proofAggregatorPrimaryFailure(): Promise<void> {
  registerSchemaIssue({
    severity: "warning",
    category: "schema",
    domain: "code",
    code: "schema_bad",
    message: "schema problem",
  });

  installBridge({
    ...countingBridge({}),
    get_validation_issues_wasm: () => "not-json{",
  });
  const invalid = await getAllValidationIssuesResult();
  check(
    invalid.status === "invalid",
    "aggregator primary-corrupt: result is invalid, not available []",
  );

  let threw = false;
  try {
    await getAllValidationIssues();
  } catch {
    threw = true;
  }
  check(
    threw,
    "legacy getAllValidationIssues: primary failure still throws (TASK-343)",
  );

  installBridge({
    ...countingBridge({}),
    get_validation_issues_wasm: () => EMPTY_LIST,
    get_sprite_image_diagnostics: () => EMPTY_LIST,
  });
  const recovered = await getAllValidationIssuesResult();
  check(
    recovered.status === "available" &&
      recovered.issues.some((i) => i.code === "schema_bad"),
    "aggregator primary failure: schema queue was not drained by the failed pass",
  );

  installBridge({});
  const absent = await getAllValidationIssuesResult();
  check(
    absent.status === "absent" && absent.error.includes("export not available"),
    "aggregator primary-absent: missing wasm getter is absent",
  );
}

// ── TASK-701 per-source partial failures + generations ─────────────

const RESYNC_ORPHANED = JSON.stringify([
  ["inst1", { active: 0, orphaned: 1, stale: 0, conflict: 0, rebound: 0 }],
]);
const SCENES_ONE_DIRTY = JSON.stringify([
  { id: "scene1", name: "Main", is_dirty: true, is_active: true },
]);

async function proofPerSourcePartialFailures(): Promise<void> {
  // Override corrupt: its own slice is invalid (never available
  // []), primary + dirty + sprite still deliver their issues.
  installBridge({
    ...countingBridge({}),
    get_resync_reports: () => "not-json{",
    list_scenes_extended: () => SCENES_ONE_DIRTY,
  });
  const overrideCorrupt = await getAllValidationIssuesResult();
  check(
    overrideCorrupt.status === "available",
    "per-source override-corrupt: top level still available (primary ok)",
  );
  if (overrideCorrupt.status !== "available") return;
  const ocSources = overrideCorrupt.sources;
  check(
    ocSources !== undefined,
    "per-source override-corrupt: sources present on available result",
  );
  if (!ocSources) return;
  check(
    ocSources.override.status === "invalid" &&
      (ocSources.override as { error: string }).error.includes(
        "get_resync_reports",
      ),
    "per-source override-corrupt: override slice invalid, naming the getter (no catch→[])",
  );
  check(
    ocSources.dirty.status === "available" &&
      (ocSources.dirty as { items: { id: string }[] }).items[0]?.id ===
        "dirty-scene-scene1",
    "per-source override-corrupt: dirty slice available with its issue",
  );
  eq(
    overrideCorrupt.issues.map((i) => i.id).sort(),
    ["dirty-scene-scene1", "w1"],
    "per-source override-corrupt: flat issues keep primary+dirty, drop only override",
  );
  const legacyAfterOverride = await getAllValidationIssues();
  eq(
    legacyAfterOverride.map((i) => i.id).sort(),
    ["dirty-scene-scene1", "sprite-image-hero.png", "w1"],
    "legacy after override-corrupt: no throw, override slice only dropped",
  );

  // Override getter missing: absent, not invalid and not [].
  const withoutOverride = { ...countingBridge({}) };
  delete withoutOverride["get_resync_reports"];
  installBridge(withoutOverride);
  const overrideAbsent = await getAllValidationIssuesResult();
  check(
    overrideAbsent.status === "available" &&
      overrideAbsent.sources?.override.status === "absent",
    "per-source override-absent: missing getter is absent for override only",
  );

  // Dirty corrupt + non-array: dirty slice invalid, named; the
  // valid override slice still delivers its issue.
  installBridge({
    ...countingBridge({}),
    get_resync_reports: () => RESYNC_ORPHANED,
    list_scenes_extended: () => "corrupt{",
  });
  const dirtyCorrupt = await getAllValidationIssuesResult();
  check(
    dirtyCorrupt.status === "available" &&
      dirtyCorrupt.sources?.dirty.status === "invalid" &&
      dirtyCorrupt.sources.override.status === "available" &&
      dirtyCorrupt.issues.some((i) => i.id === "override-orphaned-inst1"),
    "per-source dirty-corrupt: dirty invalid, override issue kept",
  );

  installBridge({
    ...countingBridge({}),
    list_scenes_extended: () => '{"id":"scene1"}',
  });
  const dirtyNonArray = await getAllValidationIssuesResult();
  check(
    dirtyNonArray.status === "available" &&
      dirtyNonArray.sources?.dirty.status === "invalid",
    "per-source dirty-nonarray: non-array payload is invalid, not empty",
  );

  // Valid [] differs per source: with override/dirty getters
  // returning [], those slices are available with no items while a
  // corrupt sprite getter stays invalid.
  installBridge({
    ...countingBridge({}),
    get_sprite_image_diagnostics: () => "corrupt{",
  });
  const emptySecondaries = await getAllValidationIssuesResult();
  check(
    emptySecondaries.status === "available",
    "per-source valid []: top level available",
  );
  if (emptySecondaries.status !== "available" || !emptySecondaries.sources) {
    return;
  }
  const esSources = emptySecondaries.sources;
  check(
    esSources.override.status === "available" &&
      (esSources.override as { items: unknown[] }).items.length === 0 &&
      esSources.dirty.status === "available" &&
      esSources.sprite.status === "invalid",
    "per-source valid []: override/dirty available-empty, sprite invalid — slices independent",
  );
}

async function proofPrimaryFailureCarriesSecondaries(): Promise<void> {
  registerSchemaIssue({
    severity: "warning",
    category: "schema",
    domain: "code",
    code: "schema_after_primary_failure",
    message: "must survive the failed pass",
  });
  installBridge({
    ...countingBridge({}),
    get_validation_issues_wasm: () => "not-json{",
    get_resync_reports: () => RESYNC_ORPHANED,
    list_scenes_extended: () => SCENES_ONE_DIRTY,
  });
  const failed = await getAllValidationIssuesResult();
  check(
    failed.status === "invalid",
    "primary-failure-carries: top level invalid (primary corrupt)",
  );
  const failedSources = failed.sources;
  check(
    failedSources !== undefined &&
      failedSources.override.status === "available" &&
      failedSources.dirty.status === "available" &&
      failedSources.sprite.status === "available",
    "primary-failure-carries: secondary observations ride the failed pass",
  );
  check(
    failedSources?.primary.status === "invalid" &&
      failed.sprite?.status === "available",
    "primary-failure-carries: primary slice invalid beside available sprite",
  );

  installBridge(countingBridge({}));
  const recovered = await getAllValidationIssuesResult();
  check(
    recovered.status === "available" &&
      recovered.issues.some((i) => i.code === "schema_after_primary_failure"),
    "primary-failure-carries: schema queue not drained by the failed pass",
  );
}

async function proofSourceGenerationsIncrease(): Promise<void> {
  installBridge(countingBridge({}));
  const first = await getAllValidationIssuesResult();
  const second = await getAllValidationIssuesResult();
  check(
    first.status === "available" && second.status === "available",
    "generations: both passes available",
  );
  if (first.status !== "available" || second.status !== "available") return;
  const gens = (r: typeof first) => ({
    primary: r.sources?.primary.generation ?? -1,
    override: r.sources?.override.generation ?? -1,
    dirty: r.sources?.dirty.generation ?? -1,
    sprite: r.sources?.sprite.generation ?? -1,
  });
  const g1 = gens(first);
  const g2 = gens(second);
  check(
    g1.primary > 0 &&
      g2.primary > g1.primary &&
      g2.override > g1.override &&
      g2.dirty > g1.dirty &&
      g2.sprite > g1.sprite,
    "generations: every source generation grows pass over pass (primary/override/dirty/sprite)",
  );

  // Standalone sprite polls share the sprite counter with the
  // aggregator's sprite slice, so overlap stays comparable.
  const poll = await fetchSpriteIssues();
  check(
    poll.status === "available" && (poll.generation ?? 0) > g2.sprite,
    "generations: standalone sprite poll generation continues the sprite sequence",
  );

  // A corrupt material getter is named when image is fine.
  installBridge({
    get_sprite_image_diagnostics: () => SPRITE_IMAGE_PAYLOAD,
    get_sprite_material_diagnostics: () => "corrupt{",
    get_texture_profile_diagnostics: () => EMPTY_LIST,
  });
  const materialCorrupt = await fetchSpriteIssues();
  check(
    materialCorrupt.status === "invalid" &&
      materialCorrupt.error.includes("get_sprite_material_diagnostics"),
    "sprite fetch: corrupt material getter is invalid and named (image ok)",
  );
}

// ── TASK-787 navigation target + copiable diagnostic ─────────────────

function proofNavigation787(): void {
  // Missing texture WITH the referencing entity (Rust producer now
  // records it): the resolvable holder wins over the missing asset.
  const withEntity = mapSpriteDiagnostics(
    [
      {
        asset: "ghost787.png",
        error: "entry not found",
        entity: "entity ent787",
      },
    ],
    [],
    [],
  );
  eq(withEntity.length, 1, "787: one sprite-image issue mapped");
  eq(
    withEntity[0].affected_entity_id,
    "ent787",
    "787: sprite diagnostic carries the referencing entity",
  );
  eq(
    resolveValidationIssueTarget(withEntity[0]),
    { kind: "entity", entityId: "ent787" },
    "787: missing texture resolves to its holder entity, not the missing asset",
  );

  // Legacy payload without entity: falls back to the asset itself.
  const legacy = mapSpriteDiagnostics(
    [{ asset: "ghost787.png", error: "entry not found" }],
    [],
    [],
  );
  eq(
    resolveValidationIssueTarget(legacy[0]),
    { kind: "asset", assetId: "ghost787.png" },
    "787: entity-less sprite diagnostic resolves to its asset",
  );

  // Broken motion bond (doctor projection shape): rig wins over scene.
  const motion: ValidationIssue = {
    id: "doctor-dangling_reference-clip:walk_787[ghost_bone_787]->bone:ghost_bone_787",
    severity: "error",
    category: "other",
    domain: "runtime",
    code: "dangling_reference",
    message: "clip track references a bone that does not exist in the skeleton",
    affected_scene_id: "task787-scene",
    resource_ref: "bone:ghost_bone_787",
    holder_ref: "clip:walk_787",
    revision: "rev-0123456789abcdef",
    cause:
      "clip 'walk_787' track bone 'ghost_bone_787' scanned against skeleton bones",
  };
  eq(
    resolveValidationIssueTarget(motion),
    { kind: "rig", resourceRef: "bone:ghost_bone_787" },
    "787: broken motion bond resolves to the Rig Studio",
  );
  const motionCopy = formatValidationDiagnosticCopy(motion);
  check(
    motionCopy.includes("code: dangling_reference") &&
      motionCopy.includes("resource: bone:ghost_bone_787") &&
      motionCopy.includes("holder: clip:walk_787") &&
      motionCopy.includes("revision: rev-0123456789abcdef") &&
      motionCopy.includes("cause: clip 'walk_787' track bone 'ghost_bone_787'"),
    "787: copiable diagnostic carries code/resource/holder/revision/cause verbatim",
  );

  // No resolvable resource: target none, copy still complete.
  const orphan: ValidationIssue = {
    id: "schema-1",
    severity: "error",
    category: "schema",
    domain: "code",
    code: "task787_unresolvable",
    message: "no reference anywhere",
  };
  eq(
    resolveValidationIssueTarget(orphan),
    { kind: "none" },
    "787: issue without any reference resolves to none (opens nothing)",
  );
  const orphanCopy = formatValidationDiagnosticCopy(orphan);
  check(
    orphanCopy.includes("code: task787_unresolvable") &&
      orphanCopy.includes("resource: (unresolved)") &&
      orphanCopy.includes("message: no reference anywhere"),
    "787: unresolvable diagnostic stays copiable with its code and message",
  );
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofDecoder();
  proofMapper();
  await proofFetchSpriteIssues();
  await proofAggregatorSinglePass();
  await proofAggregatorSpriteCorruptStaysInvalid();
  await proofAggregatorPrimaryFailure();
  await proofPerSourcePartialFailures();
  await proofPrimaryFailureCarriesSecondaries();
  await proofSourceGenerationsIncrease();
  proofNavigation787();
  console.log(
    `VALIDATION-CENTER NODE PROOF (TASK-675): PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
