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
 */

import { getEngineBridge } from "../engine-bridge";
import { __resetEditorGatewayForTests } from "./EditorGateway";
import {
  decodeDiagnosticList,
  fetchSpriteIssues,
  getAllValidationIssues,
  getAllValidationIssuesResult,
  getValidationIssues,
  mapSpriteDiagnostics,
  registerSchemaIssue,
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

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofDecoder();
  proofMapper();
  await proofFetchSpriteIssues();
  await proofAggregatorSinglePass();
  await proofAggregatorSpriteCorruptStaysInvalid();
  await proofAggregatorPrimaryFailure();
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
