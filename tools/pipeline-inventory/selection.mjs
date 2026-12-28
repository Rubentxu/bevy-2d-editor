// Impact selection (TASK-244, R11; TASK-399 proportional by verifiable
// impact; TASK-404 transitive impact + capability/Gallery/GUI witnesses):
// given changed paths, emit the proportional focal test commands
// instead of the full battery. This selector does NOT certify anything:
// it only prints a plan. Certification stays with the mandatory gates
// (quick/contracts/full pipelines); a focal plan is a development
// accelerator, never a substitute for those gates.
// Pyramid levels (see docs/testing/pyramid.md):
//   L0 pure Rust math/model   editor-model
//   L1 Bevy headless runtime  editor-application, editor-bevy, gameplay-runtime, editor-protocol
//   L2 offscreen render       examples-bevy-harness (--ignored suites)
//   L3 Playwright real UX     frontend specs/configs only
// Verifiable impact (TASK-399), derived from on-disk evidence, never
// guessed: Gallery manifests select the gallery_corpus target (it derives
// its fixtures from gallery/*.gallery.json); frontend node proofs
// (frontend/src/**/*.test.ts) are bundled+executed like the quick gate
// does; a crate src change adds a `--lib` compile witness for every
// direct path-dependence, on top of the curated dependent witnesses
// below. TASK-425: cargo metadata is the SINGLE source for test
// targets, declared features and the dependency graph — the retired
// textual reverseDependents (regex over Cargo.toml) and the .rs
// filename listing are gone (census: no consumer remained), so a
// target is selected exactly as declared in metadata and anything
// metadata does not declare escalates to full.
// Transitive impact (TASK-404): the reverse path-dependency graph and
// the declared features come from `cargo metadata --no-deps` (never from
// regex over Cargo.toml, never guessed). A src change selects a `--lib`
// compile witness for EVERY transitive dependent (distance = BFS hops in
// the reverse graph), plus:
//   - capability witnesses: editor-protocol changes additionally run
//     capability_inventory/capability_passport and the served-inventory
//     test in editor-application's scene_cli target (single-test filter);
//     editor-application changes are covered by that same full target.
//   - Gallery witness: changes in editor-model / editor-protocol /
//     gameplay-runtime / editor-application also run gallery_corpus,
//     which derives its fixtures from gallery/*.gallery.json on disk.
//   - feature witnesses: `cfg(feature = ...)` references in the changed
//     src files are resolved against the crate's declared features in
//     cargo metadata (expanding `default` and cross-crate features such
//     as `gameplay-runtime/bevy2d`). Features outside `default` get an
//     own-crate `--features` witness; a direct dependent whose edge
//     disables default features (and whose own default does not
//     re-enable the feature cross-crate) gets a namespaced
//     `--features <crate>/<feature>` witness.
//   - GUI functional witness: a rendered-UI change (frontend/src/**/*.tsx,
//     excluding *.test.*) additionally selects the existing
//     capabilities-smoke Playwright spec under the smoke config, when
//     that spec exists on disk. Plain .ts changes rely on tsc/lint plus
//     the node proofs (no browser witness), as before TASK-404.
// Fallback rule (AC2): any uncertainty — build manifests, lockfile, cargo
// config, pipelines themselves, this tool, the receipt tooling
// (tools/pipeline-receipts), build scripts/benches/examples dirs,
// frontend manifests/configs, gate scripts (scripts/), unknown paths,
// changes spanning >2 crates, cargo metadata unavailable/unparseable,
// a changed crate absent from the workspace metadata, a path dependency
// leaving the workspace, undeclared or dangling feature references,
// feature-gated changes with transitive-only dependents (whose feature
// configuration --no-deps metadata cannot resolve), missing capability /
// gallery / GUI witness targets, an unverifiable focal pair (TASK-487:
// missing witness files, --list error, zero discovered tests, or no
// Playwright to list with), a changed test file or witness target
// not declared in cargo metadata, a shared-support change in a crate
// declaring no test targets, or unreadable changed src files —
// selects the FULL workspace command and never leaks focal steps accrued
// earlier in the same plan. The selector only prints the plan; executing
// the full gate stays a supervisor step.
// TASK-501 (R11-L): declaration, discovery and execution are kept
// epistemically separate in every focal plan. The selector emits
// only DECLARED lanes (static intent from spec<->config resolution)
// upgraded to DISCOVERED when a real Playwright --list proves >=1
// case for that exact pair (one --list per config per invocation,
// cached; Quick itself never lists — verification lives here and in
// the Full discovery contrast). Discovery is never execution: the
// plan records focal.declared / focal.discovered / focal.unverified
// and claims execution of nothing. A pair that cannot be verified
// (name/config mismatch, ambiguous resolution, missing files,
// --list error, zero discovered cases, no local Playwright) either
// escalates the whole plan to full or is named in focal.unverified;
// it is never counted as covered. The R11-CI-02 probe showed
// non-witness pairs emitting "really contains" with zero discovery
// checks; since TASK-501 every focal lane goes through the single
// pushFocalLane verification path.
// TASK-513 (R12-J): identity and freshness of that discovery. The
// pair identity is the CANONICAL tests-relative path (never the
// basename: a root homonym must not credit a nested spec, nor the
// reverse), and every discovered entry carries an identity stamp
// (canonical config/spec paths + sha256 of their current contents,
// focalPairIdentity). The --list cache lives per planSelection call,
// never at module scope: a second plan in a long-lived process
// re-lists instead of inheriting the first plan's coverage, and a
// config/spec edited during its own --list makes the discovery
// stale (escalates, claims nothing). focalDiscoveryFreshness
// re-checks a recorded stamp against disk (content edited, file
// renamed away, stamp tampered/absent => stale, named explicitly).
// A foreign/malformed --list report is list-error, not a valid
// empty listing (parseListJson schema check).
// TASK-607 (L17-10): change-kind lanes. Text/dialog contracts,
// physics without a screen, and the final graphical/delivery proof
// are selected by what changed, on top of the generic impact model:
// localization changes select their headless contract tests and
// dialog components select the import-dialog spec; physics changes
// select the eight editor-bevy differentials plus the canonical
// differential contract and the historical controls (undo/redo +
// history authority); delivery changes (game build/plan + the
// build-game.sh wrapper) select the clean-export contracts, which
// assemble into fresh temp outputs. Every lane target must be
// declared in cargo metadata (TASK-425): an undeclared witness or a
// physics/text surface outside the exact trigger sets escalates the
// whole plan to full — uncertain selection widens, never shrinks
// (AC3). Queue/compile/test times are recorded separately by the
// executor (plan.timings stays null here: the selector executes
// nothing; scripts/build-game.sh prints its own timings line).
// Receipt reuse (TASK-390 identity; TASK-402 shared contract): with
// caller-supplied head+treeKey (tools/pipeline-receipts/tree-key.sh; the
// fingerprint is never recomputed here) the plan reports the quick
// receipt state — valid / stale / incomplete / absent / unparseable /
// not_checked — using the single validation contract in
// tools/pipeline-receipts/receipt-contract.mjs (also behind
// check-quick-receipt.mjs and record-receipt.sh). The status is
// informational: it never removes a step, so mandatory gates stay intact.
// TASK-728 (R26 b46): opt-in LOCAL execution of a focal plan, with no
// new scheduler. Plain CLI invocation still only prints the plan (a
// recommendation, never a PASS: every plan carries
// execution.verdict "NOT_RUN" until actually run). With --execute the
// plan is first validated — every command must parse to a known
// argv shape (validatePlanCommands: cargo/node/npx-playwright/static
// forms only, no shell metacharacters beyond the known env prefix and
// `&&` segment joins) and the plan's revision stamp (head+treeKey from
// planSelection) must equal the current revision
// (captureCurrentRevision: git HEAD + tools/pipeline-receipts/
// tree-key.sh, the single fingerprint implementation). A stale,
// unstamped or unvalidatable plan is refused explicitly (verdict
// NOT_RUN, exit 2, zero steps run) instead of executing a command
// invented for another revision. A full-mode plan additionally
// refuses without --allow-full (AC3): uncertainty never launches the
// full battery unattended, and Quick/Contracts/Full stay mandatory
// and untouched — focal execution is a development accelerator,
// never certification. Each executed step reports its own result
// (PASS/FAIL, exit code, duration, output tail) and what it covers
// (coverageForStep: cargo crate/target, Playwright config/specs with
// the discovered case count from focal.discovered or an explicit
// unverified marking, inventory/node-proof/static lanes); the
// top-level verdict is PASS only when every step ran and exited 0.
// A saved plan can be re-validated without running it via
// --plan-file <json> (validation + freshness report, verdict NOT_RUN).
// Usage: node selection.mjs --files <path>[,<path>...] [--full] [--root <dir>]
//        [--receipt-head <sha> --receipt-tree <key>]
//        [--execute [--allow-full] | --plan-file <plan.json> [--execute]]
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { discoverNodeProofs, nodeProofCommand } from "./node-proofs.mjs";
import { configProjects, globToRegExp, listFiles, specTags } from "./spec-coverage.mjs";
import { cachedRealLister, listErrorCause, parseListJson } from "./playwright-discovery.mjs";
import { readReceipt, receiptProblems } from "../pipeline-receipts/receipt-contract.mjs";

const CARGO = "CARGO_TARGET_DIR=$PWD/target bld rust cargo test";
const FULL_COMMAND = `${CARGO} --workspace --all-targets --locked`;
const INVENTORY_COMMAND = "node tools/pipeline-inventory/inventory.mjs";

// Curated behavioral witnesses for src changes (the dependency fan-out
// itself comes from the cargo metadata graph below, TASK-404/425).
// editor-model feeds every adapter; a model change must re-run the
// differential witnesses that compare pure FK/service state headlessly.
const DEPENDENT_WITNESSES = {
  "editor-model": [
    { level: "L1", command: `${CARGO} -p editor-application --test rig_parity --locked`, reason: "model dependent: rig differential parity" },
    { level: "L1", command: `${CARGO} -p editor-bevy --test rig_runtime --locked`, reason: "model dependent: Bevy headless FK witness" },
  ],
  "gameplay-runtime": [
    { level: "L1", command: `${CARGO} -p editor-application --test differential_contract --locked`, reason: "runtime dependent: differential contract" },
  ],
};

// TASK-404 capability witnesses: existing targets only, never invented.
// editor-protocol owns the capability inventory/passport contracts; the
// served inventory is witnessed cross-crate by the single filtered test
// in editor-application's scene_cli target (TASK-171). An
// editor-application src change runs that whole target via the generic
// crate-target loop, so its filtered witness is skipped there (subset).
const CAPABILITY_WITNESSES = {
  "editor-protocol": [
    { crate: "editor-protocol", target: "capability_inventory" },
    { crate: "editor-protocol", target: "capability_passport" },
    { crate: "editor-application", target: "scene_cli", filter: "capabilities_command_serves_task171_inventory" },
  ],
  "editor-application": [
    { crate: "editor-application", target: "scene_cli", filter: "capabilities_command_serves_task171_inventory" },
  ],
};

// TASK-404 Gallery witness: gallery_corpus derives its fixtures from
// gallery/*.gallery.json and exercises these crates through
// editor-application's gallery service.
const GALLERY_WITNESS_CRATES = new Set([
  "editor-model",
  "editor-protocol",
  "gameplay-runtime",
  "editor-application",
]);
// TASK-404 GUI functional witness: existing smoke spec only.
const GUI_WITNESS_SPEC = join("frontend", "tests", "capabilities-smoke.spec.ts");
const GUI_WITNESS_COMMAND =
  "cd frontend && npx playwright test --config=playwright.smoke.config.ts tests/capabilities-smoke.spec.ts";
// TASK-447: course Add Component regression (L9) — focal lane on its
// own port/config; gate coverage runs in the domain cohort (full
// pipeline). Never part of the quick gate (no Playwright there).
const COURSE_REGRESSION_COMMAND =
  "cd frontend && npx playwright test --config=playwright.task447.config.ts tests/task447-course-add-component.spec.ts";
// TASK-466: exact Add Component route (button -> handler -> verifier
// -> gateway -> Rust processor/bindings -> course adapter/spec).
// A change to ANY node selects the course regression once (push
// dedups by command); a missing required file escalates to full
// (AC2), never a silent drop. TASK-460's single verdict lives in
// the adapter + task447 spec, so covering them covers 460; the
// TASK-442 sister spec keeps its own focal config lane below.
const COURSE_SPEC_PATH = "frontend/tests/task447-course-add-component.spec.ts";
const COURSE_CONFIG_PATH = "frontend/playwright.task447.config.ts";
const COURSE_ADAPTER_PATH = "frontend/tests/course/add-component.ts";
const COURSE_REQUIRED_FILES = [COURSE_SPEC_PATH, COURSE_CONFIG_PATH, COURSE_ADAPTER_PATH];
const COURSE_ROUTE_FRONTEND = new Set([
  "frontend/src/components/AddComponentButton.tsx",
  "frontend/src/hooks/useSceneHandlers.ts",
  "frontend/src/hooks/scene-state-controller.ts",
  "frontend/src/services/EditorGateway.ts",
]);
const COURSE_ROUTE_RUST = new Set([
  "crates/editor-model/src/command.rs",
  "crates/editor-application/src/authoring.rs",
  "crates/editor-bevy/src/processor.rs",
  "crates/editor-bevy/src/lib.rs",
]);
// TASK-487 (R10-G): bridge availability witnesses (E-014). The two
// bridge routes — engine-bridge (dispatch_command wrapper + logic
// export registry) and bridge-call (availability detection) — are
// witnessed in the browser by the TASK-442/455/459 dedicated lanes;
// before this task they selected only tsc/lint + node proofs. A
// change to EITHER file selects each lane once (push dedups); the
// course regression (447) is NOT fired by bridge changes (R10 probe:
// no course lane for unrelated journeys). Each pair is verified by
// real Playwright discovery below before its lane is emitted.
const BRIDGE_WITNESSES = [
  { config: "playwright.task442.config.ts", spec: "task442-wasm-availability.spec.ts" },
  { config: "playwright.task455.config.ts", spec: "task455-add-component-degraded.spec.ts" },
  { config: "playwright.task459.config.ts", spec: "task459-logic-capability.spec.ts" },
];
const BRIDGE_ROUTE_FILES = new Set([
  "frontend/src/engine-bridge.ts",
  "frontend/src/services/bridge-call.ts",
]);
const WITNESS_BY_CONFIG = new Map(BRIDGE_WITNESSES.map((w) => [w.config, w]));
// TASK-513: the lane names the spec by its canonical tests-relative
// path (`tests/<rel>`), so a nested spec's lane runs that file —
// never a same-named root file.
const focalLaneCommand = (config, specRel) =>
  `cd frontend && npx playwright test --config=${config} tests/${specRel}`;
// TASK-607 (L17-10): exact change-kind trigger sets (see header).
// Texto -> diálogo: localization contracts headless (sin pantalla)
// plus the import-dialog graphical proof for dialog components
// (declared by the full cohort config, --list-verified, TASK-501).
const TEXTO_RUST_WITNESSES = {
  "crates/editor-model/src/localization.rs": [{ crate: "editor-model", target: "localization" }],
  "crates/editor-application/src/localization_service.rs": [
    { crate: "editor-semantic-cohort", target: "localization_service" },
  ],
};
const DIALOG_FRONTEND_FILES = new Set([
  "frontend/src/components/ConfirmDialog.tsx",
  "frontend/src/components/PromptDialog.tsx",
  "frontend/src/components/UnsavedChangesDialog.tsx",
  "frontend/src/components/AssetUnsavedChangesDialog.tsx",
  "frontend/src/components/CodeUnsavedChangesDialog.tsx",
  "frontend/src/components/NoSavedProjectDialog.tsx",
  "frontend/src/components/ImportDialog.tsx",
  "frontend/src/components/BuildExportDialog.tsx",
  "frontend/src/components/PlayWindowDialog.tsx",
]);
const DIALOG_SPEC = { config: "playwright.full.config.ts", spec: "import-dialog.spec.ts" };
// Física sin pantalla -> los ocho diferenciales de editor-bevy, el
// contrato diferencial canónico y los controles históricos.
const FISICA_TRIGGER_FILES = new Set([
  "crates/editor-model/src/physics.rs",
  "crates/gameplay-runtime/src/collision.rs",
  "crates/gameplay-runtime/src/movement.rs",
  "crates/gameplay-runtime/src/jump.rs",
  "crates/gameplay-runtime/src/enemy_patrol.rs",
  "crates/gameplay-runtime/src/runtime.rs",
  "crates/gameplay-runtime/src/replay.rs",
]);
const FISICA_DIFFERENTIALS = [
  { crate: "editor-bevy", target: "actuator_parity" },
  { crate: "editor-bevy", target: "gameplay_lab_parity" },
  { crate: "editor-bevy", target: "hot_reload_play_mode_parity" },
  { crate: "editor-bevy", target: "kernel_legacy_parity" },
  { crate: "editor-bevy", target: "keyboard_input_state_parity" },
  { crate: "editor-bevy", target: "preview_inspector_parity" },
  { crate: "editor-bevy", target: "replay_preview_differential" },
  { crate: "editor-bevy", target: "runtime_buses_parity" },
  { crate: "editor-application", target: "differential_contract" },
];
const HISTORICAL_CONTROLS = [
  { crate: "editor-application", target: "changeset_undo_redo" },
  { crate: "editor-bevy", target: "task507_history_authority" },
];
// Entrega -> exportación limpia (fresh temp outputs, no reuse).
const ENTREGA_TRIGGER_FILES = new Set([
  "crates/editor-application/src/doctor/game_build.rs",
  "crates/editor-application/src/doctor/game_plan.rs",
  "crates/editor-application/src/doctor/game_build_cli.rs",
  "crates/editor-application/src/bin/editor-build-cli.rs",
  "scripts/build-game.sh",
]);
const ENTREGA_WITNESSES = [
  { crate: "editor-application", target: "game_build" },
  { crate: "editor-application", target: "game_plan" },
];
// TASK-449: focal specs wired into the existing domain/full cohorts
// (inventory coverage); their dedicated playwright.taskXXX.config.ts
// stay focal launchers on own ports. A change to one selects its
// focal lane (L3). Never part of the quick gate (no Playwright there).
// task438 shares the task428 config (own port 53128) per its header.
// TASK-468: same wiring for the R8 focal specs; task465 shares its
// config (own port 53165) between the harness and real-app specs.
const FOCAL_SPEC_LANES = {
  "frontend/playwright.task428.config.ts":
    "cd frontend && npx playwright test --config=playwright.task428.config.ts tests/task428-snapshot-observation.spec.ts tests/task438-coherent-observation.spec.ts",
  "frontend/playwright.task442.config.ts":
    "cd frontend && npx playwright test --config=playwright.task442.config.ts tests/task442-wasm-availability.spec.ts",
  "frontend/playwright.task443.config.ts":
    "cd frontend && npx playwright test --config=playwright.task443.config.ts tests/task443-boot-menus.spec.ts",
  "frontend/playwright.task444.config.ts":
    "cd frontend && npx playwright test --config=playwright.task444.config.ts tests/task444-scene-navigation.spec.ts",
  "frontend/playwright.task445.config.ts":
    "cd frontend && npx playwright test --config=playwright.task445.config.ts tests/task445-reparent-probe.spec.ts",
  "frontend/playwright.task446.config.ts":
    "cd frontend && npx playwright test --config=playwright.task446.config.ts tests/task446-action-catalog.spec.ts",
  "frontend/playwright.task448.config.ts":
    "cd frontend && npx playwright test --config=playwright.task448.config.ts tests/task448-about-version.spec.ts",
  "frontend/playwright.task451.config.ts":
    "cd frontend && npx playwright test --config=playwright.task451.config.ts tests/task451-duplicate-key.spec.ts",
  "frontend/playwright.task453.config.ts":
    "cd frontend && npx playwright test --config=playwright.task453.config.ts tests/task453-logicbinding-problems.spec.ts",
  "frontend/playwright.task454.config.ts":
    "cd frontend && npx playwright test --config=playwright.task454.config.ts tests/task454-scene-tabs.spec.ts",
  "frontend/playwright.task455.config.ts":
    "cd frontend && npx playwright test --config=playwright.task455.config.ts tests/task455-add-component-degraded.spec.ts",
  "frontend/playwright.task456.config.ts":
    "cd frontend && npx playwright test --config=playwright.task456.config.ts tests/task456-asset-add-entity.spec.ts",
  "frontend/playwright.task457.config.ts":
    "cd frontend && npx playwright test --config=playwright.task457.config.ts tests/task457-cta-consistency.spec.ts",
  "frontend/playwright.task458.config.ts":
    "cd frontend && npx playwright test --config=playwright.task458.config.ts tests/task458-single-scene-dirty-guard.spec.ts",
  "frontend/playwright.task459.config.ts":
    "cd frontend && npx playwright test --config=playwright.task459.config.ts tests/task459-logic-capability.spec.ts",
  "frontend/playwright.task464.config.ts":
    "cd frontend && npx playwright test --config=playwright.task464.config.ts tests/task464-shared-availability.spec.ts",
  "frontend/playwright.task465.config.ts":
    "cd frontend && npx playwright test --config=playwright.task465.config.ts tests/task465-reparent-real.spec.ts tests/task465-reparent-validation.spec.ts",
  "frontend/playwright.task467.config.ts":
    "cd frontend && npx playwright test --config=playwright.task467.config.ts tests/task467-logic-binding-change.spec.ts",
};

// TASK-487: spec -> containing dedicated config, DERIVED from the
// TASK-478 per-project declaration (configProjects) instead of a new
// hand-kept spec list (the wave keeps generating taskNNN specs whose
// configs would rot a manual table). A dedicated config claims a
// spec by project-name stem (project "task455" / spec "task455-...",
// the repo-wide convention, covering configs with no testMatch) or
// by an explicit project testMatch (covering shared configs). The
// pre-existing FOCAL_SPEC_LANES table is consulted last, parsed into
// spec->config pairs, for the one shared-config anomaly derivation
// cannot see (task438 runs under the task428 config). Cohort configs
// (domain/full/...) never claim focally: their lane is the cohort.
// TASK-501 (R11-L): the project NAME is only a hint, never proof of
// declaration. A stem-named project claims the spec only when its
// declaration actually covers it (explicit testMatch match, or no
// testMatch at all), the project does not testIgnore it, and its
// grep (if any) matches the spec's static tags. A stem-named config
// whose project does NOT declare the spec is a name/config mismatch:
// resolveFocalConfig reports it ({mismatch}) so the caller escalates
// instead of emitting a focal lane from the name alone (R11-CI-02
// probe: a renamed testMatch left the stem claiming a spec
// Playwright would never discover there).
const diskPlaywrightConfigs = (root) => {
  const dir = join(root, "frontend");
  if (!existsSync(dir)) return [];
  return readdirSync(dir).filter((n) => /^playwright.*\.config\.ts$/.test(n)).sort();
};
const DEDICATED_CONFIG_RE = /^playwright\.task\d+\.config\.ts$/;
const specStem = (base) => base.match(/^(task\d+)-/)?.[1] ?? null;
// TASK-513: declaration patterns match the canonical tests-relative
// path ONLY. Testing the basename as well let a bare-filename
// pattern declare (or ignore) a same-named spec nested in another
// directory; a pattern that means a nested spec must say so
// (`**/` or the exact relative path), exactly as the file Playwright
// reports in --list is identified.
const patternHit = (pattern, relToTests) => globToRegExp(pattern).test(relToTests);
const matchesAnyPattern = (patterns, relToTests) => (patterns ?? []).some((p) => patternHit(p, relToTests));

// Static declaration check for one project of a dedicated config
// against one spec (TASK-501): returns {declared, via} where via is
// "explicit" (testMatch match), "stem" (name match with no explicit
// testMatch — Playwright discovery by convention, still to be proven
// by --list), or null when the project does not declare the spec
// (testMatch mismatch, testIgnored, or grep without the spec's tag).
// `tags` is the spec's static tag set (specTags) or null when the
// spec file is unreadable/missing: a grep-filtered project then
// cannot declare it.
function projectDeclaration(project, relToTests, base, tags) {
  if (matchesAnyPattern(project.testIgnore, relToTests)) return { declared: false, via: null };
  if (project.grep && !(tags?.has(project.grep) ?? false)) return { declared: false, via: null };
  if (project.testMatch !== null && project.testMatch !== undefined) {
    return matchesAnyPattern(project.testMatch, relToTests)
      ? { declared: true, via: "explicit" }
      : { declared: false, via: null };
  }
  return project.name === specStem(base) ? { declared: true, via: "stem" } : { declared: false, via: null };
}

function specStaticTags(root, specPath) {
  try {
    return specTags(readFileSync(join(root, specPath), "utf8"));
  } catch {
    return null;
  }
}

export function resolveFocalConfig(root, specPath) {
  const base = specPath.split("/").pop();
  const relToTests = specPath.replace(/^frontend\/tests\//, "");
  const stem = specStem(base);
  const tags = specStaticTags(root, specPath);
  const declared = []; // {config, via}
  const mismatches = [];
  for (const config of diskPlaywrightConfigs(root).filter((c) => DEDICATED_CONFIG_RE.test(c))) {
    const { projects } = configProjects(root, config);
    const evals = projects.map((p) => ({ project: p, ...projectDeclaration(p, relToTests, base, tags) }));
    const hit = evals.find((e) => e.declared);
    if (hit) {
      declared.push({ config, via: hit.via });
      continue;
    }
    if (stem && projects.some((p) => p.name === stem)) {
      const named = evals.find((e) => e.project.name === stem);
      const why = matchesAnyPattern(named.project.testIgnore, relToTests)
        ? "its project testIgnores the spec"
        : named.project.grep && !(tags?.has(named.project.grep) ?? false)
          ? `its project greps @${named.project.grep} which the spec does not carry`
          : "its project testMatch does not declare the spec";
      mismatches.push(`${config} (project "${stem}" matches the spec name but ${why})`);
    }
  }
  if (declared.length === 1) return { config: declared[0].config, via: declared[0].via };
  if (declared.length > 1) return { ambiguous: declared.map((d) => d.config) };
  for (const [configPath, command] of Object.entries(FOCAL_SPEC_LANES)) {
    const files = [...command.matchAll(/tests\/([\w\-./]+\.spec\.ts)/g)].map((m) => m[1]);
    // TASK-513: exact canonical relative path — a nested homonym of
    // a legacy-table spec must not claim the root spec's lane.
    if (files.includes(relToTests)) return { config: configPath.replace(/^frontend\//, ""), via: "legacy-table" };
  }
  if (mismatches.length > 0) return { mismatch: mismatches };
  return null;
}

// Specs a dedicated config declares, against the specs actually on
// disk (TASK-478 model), through the same TASK-501 declaration check
// as resolveFocalConfig: testIgnored or grep-filtered specs are not
// declared lanes.
export function specsForConfig(root, config) {
  const testsDir = join(root, "frontend", "tests");
  if (!existsSync(testsDir)) return [];
  const specs = listFiles(testsDir, ".spec.ts");
  const { projects } = configProjects(root, config);
  return specs.filter((spec) => {
    const base = spec.split("/").pop();
    const tags = specStaticTags(root, `frontend/tests/${spec}`);
    return projects.some((p) => projectDeclaration(p, spec, base, tags).declared);
  });
}

// TASK-513 (R12-J): canonical identities. A spec is identified by
// its path relative to frontend/tests (the exact `file` Playwright
// reports), a config by its frontend-relative path (the bare config
// name callers pass, normalized). Accepting a `frontend/...` path
// or a bare root filename is only normalization of the same
// identity: for a root spec the relative path IS the filename, and
// a nested spec can only be named by its full relative path.
export const canonicalConfigRel = (config) => String(config).replace(/^\.\//, "").replace(/^frontend\//, "");
export const canonicalSpecRel = (spec) =>
  String(spec).replace(/^\.\//, "").replace(/^frontend\/tests\//, "").split("\\").join("/");

const sha256File = (absPath) => {
  try {
    return createHash("sha256").update(readFileSync(absPath)).digest("hex");
  } catch {
    return null; // missing/unreadable: identity unverifiable, never invented
  }
};

// Identity stamp of a focal pair at this instant: canonical paths
// plus sha256 of the current file contents (the receipt contract's
// mechanism; configs/specs are small text files). A null hash means
// the file is missing/unreadable on disk right now.
export function focalPairIdentity(root, config, spec) {
  const cfg = canonicalConfigRel(config);
  const rel = canonicalSpecRel(spec);
  return {
    config: `frontend/${cfg}`,
    configSha256: sha256File(join(root, "frontend", cfg)),
    spec: `frontend/tests/${rel}`,
    specSha256: sha256File(join(root, "frontend", "tests", rel)),
  };
}

// Freshness of a previously discovered entry against current disk:
// fresh only when the stamp exists, both files are still present at
// the stamped canonical paths, and their contents still hash to the
// stamped values. Content edits, renames (the stamped path gone,
// even if a same-named file appears elsewhere), a tampered stamp
// and a stamp-less legacy entry all read stale, named explicitly.
export function focalDiscoveryFreshness(root, entry) {
  const label = `${entry?.config ?? "?"} :: ${entry?.spec ?? "?"}`;
  const id = entry?.identity;
  if (!id || !id.config || !id.spec || !id.configSha256 || !id.specSha256)
    return { fresh: false, problems: [`${label}: discovered entry carries no complete identity stamp (TASK-513); re-verify`] };
  const now = focalPairIdentity(root, entry.config, entry.spec);
  const problems = [];
  if (now.config !== id.config) problems.push(`${id.config}: canonical config path differs from stamp (${now.config})`);
  if (!now.configSha256) problems.push(`${id.config}: missing or unreadable on disk since discovery; discovery stale`);
  else if (now.configSha256 !== id.configSha256) problems.push(`${id.config}: content changed since discovery (sha256 differs); discovery stale`);
  if (now.spec !== id.spec) problems.push(`${id.spec}: canonical spec path differs from stamp (${now.spec})`);
  if (!now.specSha256) problems.push(`${id.spec}: missing or unreadable on disk since discovery; discovery stale`);
  else if (now.specSha256 !== id.specSha256) problems.push(`${id.spec}: content changed since discovery (sha256 differs); discovery stale`);
  return { fresh: problems.length === 0, problems };
}

// TASK-501 + TASK-513: the single focal-pair discovery check.
// Returns {problem: null, tests: n, identity, discoveredFile} when
// Playwright discovery proves >=1 case for the (config, spec) pair —
// matched on the EXACT canonical tests-relative file Playwright
// reports, never on its basename — else {problem} naming the
// escalation cause: unverifiable identity, list-error, zero-tests,
// unparseable/foreign JSON, Playwright errors, a config/spec that
// changed during its own --list (stale), or no lister at all.
// `cache` is the per-plan Map (one --list per config within one
// planSelection call); without it every call lists fresh, so a
// standalone check never inherits an earlier process' discovery.
// Discovery is NOT execution: a --list never runs a test. Injected
// checkers receive the bare config name, exactly like
// playwright-discovery's lister (TASK-500 contract unchanged:
// {status, stdout, stderr} in, discovered/mismatch-style states out
// via the problem text).
function focalPairDiscovery(root, config, spec, listChecker = null, cache = null) {
  const cfg = canonicalConfigRel(config);
  const rel = canonicalSpecRel(spec);
  const label = `${cfg} :: ${rel}`;
  if (!listChecker && !existsSync(join(root, "frontend", "node_modules", ".bin", "playwright")))
    return { problem: `cannot determine coverage for ${label}: playwright not installed under ${root}/frontend (cannot run --list)`, tests: 0 };
  const identityBefore = focalPairIdentity(root, cfg, rel);
  const unverifiable = [
    !identityBefore.configSha256 && identityBefore.config,
    !identityBefore.specSha256 && identityBefore.spec,
  ].filter(Boolean);
  if (unverifiable.length > 0)
    return { problem: `cannot determine coverage for ${label}: identity unverifiable (missing or unreadable on disk: ${unverifiable.join(", ")}); cannot verify discovery`, tests: 0 };
  // TASK-609: the real route goes through the shared grouped,
  // fingerprinted enumeration cache (one spawn per config per
  // fingerprint in this process, shared with runContrast); an
  // injected checker keeps the fresh-per-plan contract (TASK-513),
  // and the per-plan cache above still dedups within one plan.
  let listed;
  if (cache) {
    if (!cache.has(cfg)) cache.set(cfg, listChecker ? listChecker(cfg) : cachedRealLister(root, cfg));
    listed = cache.get(cfg);
  } else {
    listed = listChecker ? listChecker(cfg) : cachedRealLister(root, cfg);
  }
  if (listed.status !== 0) {
    const tail = (listed.stderr || listed.stdout || "").trim().split("\n").slice(-3).join(" | ");
    const cause = listErrorCause(`${listed.stderr ?? ""}\n${listed.stdout ?? ""}`);
    return { problem: `cannot determine coverage for ${label}: --list exit ${listed.status}: ${tail} (cause=${cause})`, tests: 0 };
  }
  let parsed;
  try {
    parsed = parseListJson(listed.stdout);
  } catch (err) {
    return { problem: `cannot determine coverage for ${label}: unparseable --list JSON: ${err.message}`, tests: 0 };
  }
  if (parsed.errors.length > 0) {
    const first = parsed.errors[0];
    const cause = listErrorCause(first.message ?? JSON.stringify(first));
    return { problem: `cannot determine coverage for ${label}: playwright errors: ${first.message ?? JSON.stringify(first)} (cause=${cause})`, tests: 0 };
  }
  let count = 0;
  let discoveredFile = null;
  for (const [key, n] of parsed.pairs) {
    const file = key.slice(key.indexOf("::") + 2);
    if (file === rel) {
      count += n;
      discoveredFile = file;
    }
  }
  if (count === 0) return { problem: `cannot determine coverage for ${label}: Playwright discovers zero tests for the declared pair`, tests: 0 };
  const identity = focalPairIdentity(root, cfg, rel);
  const changedDuringList = [
    identity.configSha256 !== identityBefore.configSha256 && identity.config,
    identity.specSha256 !== identityBefore.specSha256 && identity.spec,
  ].filter(Boolean);
  if (changedDuringList.length > 0)
    return { problem: `stale discovery for ${label}: ${changedDuringList.join(", ")} changed during --list (sha256 identity differs from before the listing); re-verify in a new plan`, tests: 0 };
  return { problem: null, tests: count, identity, discoveredFile };
}

// Standalone pair check (TASK-501 API, TASK-513 identity): `spec`
// is the canonical tests-relative path (a bare filename names the
// root spec of that name; `frontend/tests/<rel>` is accepted and
// normalized). TASK-609: the real route may reuse this process's
// grouped listing only under an unchanged content fingerprint
// (spec/config/dependency/lockfile edits invalidate it), so its
// verdict can never inherit a previous call's discovery across a
// file change; an injected checker always lists fresh.
export function focalPairProblem(root, config, spec, listChecker = null) {
  return focalPairDiscovery(root, config, spec, listChecker).problem;
}

// TASK-425: the only test-target source is cargo metadata
// (pkg.targets with kind "test", modelled in buildImpactGraph). The
// former directory listing by .rs filename is retired: a target
// declared with a custom path/name is selected exactly as declared,
// and helper files cargo does not declare are never emitted as
// --test steps. Census: crateTestTargets had no consumer outside
// this module, so replacing its disk-based contract breaks nothing.
export function metadataTestTargets(graph, crate) {
  return graph?.crates.get(crate)?.testTargets ?? [];
}

function declaresTestTarget(graph, crate, target) {
  return metadataTestTargets(graph, crate).includes(target);
}

function isFallbackPath(p) {
  return (
    p === "Cargo.lock" ||
    p.endsWith("/Cargo.toml") ||
    p === "Cargo.toml" ||
    p.startsWith(".cargo/") ||
    p.startsWith("pipelines/") ||
    p.startsWith("tools/pipeline-inventory/") ||
    // TASK-399: the receipt identity machinery underpins the gates
    // themselves; a focal inventory step cannot witness it.
    p.startsWith("tools/pipeline-receipts/") ||
    p === "deny.toml"
  );
}

// TASK-425: reverseDependents (TASK-399 textual regex over
// Cargo.toml `path = "../<crate>"` lines) is RETIRED. Census evidence:
// a repo-wide search found zero importers or call sites outside this
// module (its only other mentions are TASK-425's own record); since
// TASK-404 the live reverse graph is buildImpactGraph over
// `cargo metadata --no-deps`, modelled from structured
// pkg.dependencies[].path — strictly more precise (handles renamed
// deps, target-specific deps, non-`../<crate>` layouts) — so nothing
// needed the textual algorithm and it was removed, not kept as a
// second source of truth.

// TASK-404: transitive impact model over `cargo metadata --no-deps`.
// buildImpactGraph is pure over the metadata object so tests can inject
// synthetic workspaces; loadCargoMetadata is the only subprocess. Any
// modelling gap lands in `problems` and the caller escalates to full.
export function buildImpactGraph(metadata) {
  const problems = [];
  if (!metadata || !Array.isArray(metadata.packages) || !Array.isArray(metadata.workspace_members)) {
    return { crates: new Map(), dependents: new Map(), edges: [], problems: ["cargo metadata lacks packages/workspace_members"] };
  }
  const memberIds = new Set(metadata.workspace_members);
  const byName = new Map();
  for (const pkg of metadata.packages) {
    if (!memberIds.has(pkg.id)) continue;
    if (byName.has(pkg.name)) problems.push(`duplicate workspace crate name: ${pkg.name}`);
    byName.set(pkg.name, pkg);
  }
  const crates = new Map();
  for (const [name, pkg] of byName) {
    // TASK-425: test targets are part of the metadata model (kind
    // "test" entries of pkg.targets). A package without a targets
    // array cannot prove which --test steps exist -> problem -> full.
    if (!Array.isArray(pkg.targets)) problems.push(`cargo metadata package ${name} lacks targets; test-target impact cannot be modelled`);
    const testTargets = [...new Set((pkg.targets ?? []).filter((t) => (t.kind ?? []).includes("test")).map((t) => t.name))].sort();
    crates.set(name, {
      name,
      manifestDir: dirname(pkg.manifest_path ?? ""),
      features: pkg.features ?? {},
      depNames: new Set((pkg.dependencies ?? []).map((d) => d.name)),
      testTargets,
    });
  }
  const dependents = new Map([...crates.keys()].map((n) => [n, []]));
  const edges = [];
  for (const pkg of byName.values()) {
    for (const dep of pkg.dependencies ?? []) {
      if (!dep.path) continue;
      const depDir = resolve(dirname(pkg.manifest_path ?? ""), dep.path);
      let target = null;
      for (const c of crates.values()) if (resolve(c.manifestDir) === depDir) { target = c; break; }
      if (!target) {
        problems.push(`path dependency ${pkg.name} -> ${dep.name} (${dep.path}) is not a workspace crate; transitive impact cannot be modelled`);
        continue;
      }
      const edge = {
        from: pkg.name,
        to: target.name,
        kind: dep.kind ?? "normal",
        features: dep.features ?? [],
        usesDefaultFeatures: dep.uses_default_features ?? true,
      };
      edges.push(edge);
      dependents.get(target.name).push(edge);
    }
  }
  return { crates, dependents, edges, problems };
}

export function transitiveDependents(graph, crate) {
  const result = new Map();
  if (!graph.crates.has(crate)) return result;
  const seen = new Set([crate]);
  let frontier = [crate];
  let distance = 0;
  while (frontier.length > 0) {
    distance += 1;
    const next = [];
    for (const cur of frontier) {
      for (const e of graph.dependents.get(cur) ?? []) {
        if (seen.has(e.from)) continue;
        seen.add(e.from);
        next.push(e.from);
        result.set(e.from, { crate: e.from, distance });
      }
    }
    frontier = next;
  }
  return result;
}

// Expand feature names of `crate` through its metadata feature map.
// Returns same-crate features reached, cross-crate `crate/feat`
// requirements (weak `?` flagged: they do not enable by themselves),
// and problems for undeclared/dangling/cyclic references. Bare items
// naming a dependency enable that dependency and are not features.
export function expandFeatureSet(graph, crate, names) {
  const same = new Set();
  const cross = new Map();
  const problems = [];
  const info = graph.crates.get(crate);
  if (!info) return { same, cross, problems: [`unknown crate ${crate}`] };
  const visit = (feat, stack) => {
    if (stack.has(feat)) {
      problems.push(`feature cycle in ${crate}: ${[...stack, feat].join(" -> ")}`);
      return;
    }
    if (!(feat in info.features)) {
      problems.push(`feature ${feat} is not declared by ${crate} in cargo metadata`);
      return;
    }
    same.add(feat);
    const nextStack = new Set(stack);
    nextStack.add(feat);
    for (const raw of info.features[feat] ?? []) {
      if (raw.startsWith("dep:")) continue;
      const weak = raw.startsWith("?");
      const item = weak ? raw.slice(1) : raw;
      if (item.includes("/")) {
        const [c, f] = item.split("/");
        cross.set(`${c}/${f}`, { crate: c, feature: f, weak });
      } else if (item in info.features) {
        visit(item, nextStack);
      } else if (!info.depNames.has(item)) {
        problems.push(`feature ${feat} of ${crate} references unknown feature or dependency ${item}`);
      }
    }
  };
  for (const n of names) visit(n, new Set());
  return { same, cross, problems };
}

export function changedCfgFeatures(content) {
  const out = new Set();
  for (const m of content.matchAll(/feature\s*=\s*"([^"]+)"/g)) out.add(m[1]);
  return [...out].sort();
}

const metadataCache = new Map();
export function loadCargoMetadata(root) {
  if (metadataCache.has(root)) return metadataCache.get(root);
  const out = execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps", "--offline"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    timeout: 120_000,
  });
  const meta = JSON.parse(out);
  metadataCache.set(root, meta);
  return meta;
}

// TASK-403: frontend node proofs run through the shared runner
// (node-proofs.mjs, profile "all" = disk discovery) — the same tool the
// quick gate invokes; bundling, cleanup and exit codes live there only.
function nodeProofStep(root) {
  const proofs = discoverNodeProofs(root);
  if (proofs.length === 0) return null;
  const rel = proofs.map((f) => f.replace(/^frontend\/src\//, "")).join(", ");
  return { level: "L1", command: nodeProofCommand("all"), reason: `frontend node proofs changed/present: ${rel}` };
}

// TASK-399 receipt state over the TASK-402 shared contract
// (tools/pipeline-receipts/receipt-contract.mjs). Informational only:
// capture/parse failures map to unparseable, never to valid.
const QUICK_CHECKS = ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"];
export function quickReceiptStatus(root, { head = null, treeKey = null } = {}) {
  if (!head || !treeKey) {
    return {
      status: "not_checked",
      detail: "caller-supplied --receipt-head/--receipt-tree required (tools/pipeline-receipts/tree-key.sh); never recomputed here",
    };
  }
  const receiptPath = join(root, "target", "pipeline-receipts", "quick.json");
  if (!existsSync(receiptPath)) return { status: "absent", detail: `no quick receipt at target/pipeline-receipts/quick.json` };
  const { receipt: r, problem } = readReceipt(receiptPath);
  if (problem) return { status: "unparseable", detail: `cannot parse ${receiptPath}` };
  const problems = receiptProblems(r, {
    head,
    treeKey,
    source: "pipelines/ci/quick.pipeline.kts",
    requiredChecks: QUICK_CHECKS,
  });
  if (problems.length === 0) {
    return { status: "valid", detail: "head+treeKey+source+checks match; plan steps unchanged (mandatory gates stay intact)" };
  }
  if (problems.some((p) => p.code === "not-object")) {
    return { status: "unparseable", detail: "receipt is not a JSON object" };
  }
  // TASK-694: a "run" problem (missing/incomplete run identity) is
  // stale evidence too — an old-format receipt is never valid here.
  if (problems.some((p) => p.code === "head" || p.code === "treeKey" || p.code === "source" || p.code === "run")) {
    const first = problems.find((p) => ["head", "treeKey", "source", "run"].includes(p.code)) ?? problems[0];
    return { status: "stale", detail: first.message };
  }
  const missing = problems.filter((p) => p.code === "checks").map((p) => p.message.replace('checks[] lacks required check "', "").replace('"', ""));
  return { status: "incomplete", detail: `checks[] lacks: ${missing.join(", ")}` };
}

export function planSelection(root, files, { full = false, head = null, treeKey = null, metadataLoader = null, listChecker = null } = {}) {
  const receipt = quickReceiptStatus(root, { head, treeKey });
  const norm = files.map((f) => f.replace(/^\.\//, "")).filter(Boolean);
  // TASK-501 (R11-L): declaration vs discovery vs execution records.
  // `declared` = pairs the static model resolves (intent); `discovered`
  // = pairs a real --list proved >=1 case for in THIS plan (never
  // execution: listing runs no test); `unverified` = focal lanes
  // emitted without a (config, spec) pair to verify, named as such
  // and never counted as covered. On a full fallback the plan claims
  // no discovered pair at all.
  const focalDeclared = [];
  const focalDiscovered = [];
  const focalUnverified = [];
  // TASK-513: the --list cache lives for THIS plan only (one --list
  // per config within the plan). Nothing at module scope: a later
  // plan in the same process re-lists, so changed configs/specs or
  // a changed listing can never inherit this plan's coverage.
  const planListCache = new Map();
  const focalSnapshot = (discovered) => ({
    declared: [...focalDeclared],
    discovered,
    unverified: [...focalUnverified],
  });
  // TASK-607 AC3: queue/compile/test recorded separately by the
  // executor of this plan (nulls here: the selector runs nothing).
  const timings607 = {
    queueMs: null,
    compileMs: null,
    testMs: null,
    note: "TASK-607 AC3: plan only — executor records queue/compile/test separately; full gates stay mandatory on publish",
  };
  // TASK-728: revision stamp of this plan (caller-supplied head+
  // treeKey, never recomputed inside planSelection) plus the honest
  // plan-only execution record: a recommendation is never a PASS.
  const revision728 = { head: head ?? null, treeKey: treeKey ?? null };
  const planOnlyExecution = {
    verdict: "NOT_RUN",
    executed: 0,
    note: "TASK-728: plan only — recommendation, never a PASS; use --execute (opt-in) to run the focal steps",
  };
  const fallback = (reason) => ({
    mode: "full",
    reason,
    revision: revision728,
    execution: planOnlyExecution,
    receipt,
    timings: timings607,
    impact: null,
    focal: focalSnapshot([]),
    steps: [
      { level: "FULL", command: FULL_COMMAND, reason },
      { level: "L0", command: INVENTORY_COMMAND, reason: "suite inventory accompanies every selection" },
    ],
  });
  if (full) return fallback("--full requested");
  if (norm.length === 0) return fallback("no changed files supplied; uncertainty falls back to full");

  const steps = [];
  const seen = new Set();
  const push = (level, command, reason) => {
    const key = command;
    if (seen.has(key)) return false;
    seen.add(key);
    steps.push({ level, command, reason });
    return true;
  };
  const cratesTouched = new Set();
  const impact = {
    crates: {},
    capabilityWitnesses: [],
    galleryWitnesses: [],
    guiWitnesses: [],
    courseWitnesses: [],
    focalWitnesses: [],
    task607: { texto: [], fisica: [], entrega: [] },
  };

  // TASK-501: the SINGLE verified focal-lane path (R11-L). Every
  // (config, spec) lane the selector emits — bridge witnesses,
  // course regression, derived focal lanes, GUI witness — goes
  // through here: config+spec existence and a real --list proving
  // >=1 discovered case per spec are proven BEFORE the lane is
  // emitted; any failure escalates to full (caller returns
  // fallback()), never a silent drop and never a coverage claim.
  // Already-selected lanes skip re-verification (dedup by command;
  // the --list itself is cached per config). Returns an escalation
  // problem or null after pushing. `via` records the declaration
  // path in focal.declared; `label` prefixes the step reason.
  const pushFocalLane = ({ config, specRels, command, triggerPath, label, via = null }) => {
    if (seen.has(command)) return null;
    for (const specRel of specRels) {
      const required = [`frontend/${config}`, `frontend/tests/${specRel}`];
      const missing = required.filter((f) => !existsSync(join(root, f)));
      if (missing.length > 0)
        return `${label} (${config} :: ${specRel}) required by ${triggerPath} but missing on disk: ${missing.join(", ")}; cannot verify impact`;
    }
    for (const specRel of specRels) {
      const { problem, tests, identity } = focalPairDiscovery(root, config, specRel, listChecker, planListCache);
      if (problem) return `${problem} (required by ${triggerPath}); escalating to full`;
      focalDeclared.push({ config, spec: specRel, via });
      // TASK-513: the discovered entry carries its identity stamp
      // (canonical config/spec paths + sha256 contents) so any later
      // consumer can re-check freshness with focalDiscoveryFreshness
      // instead of trusting this plan's word forever.
      focalDiscovered.push({ config, spec: specRel, tests, identity });
    }
    push("L3", command, `${label}: ${config} :: ${specRels.join(", ")} declared${via ? ` (${via})` : ""}, discovered >=1 case each via --list (TASK-501; plan only, NOT execution) for changed: ${triggerPath} (outside quick)`);
    return null;
  };

  // TASK-466: course regression push with its AC2 existence gate.
  // TASK-501: the pair is also --list-verified like every focal lane
  // (existence of all three required files first, as before).
  // Returns an escalation problem (caller returns fallback()) or
  // null after pushing; push dedups, so the lane is selected once.
  const pushCourseRegression = (p, detail) => {
    if (seen.has(COURSE_REGRESSION_COMMAND)) return null;
    const missing = COURSE_REQUIRED_FILES.filter((f) => !existsSync(join(root, f)));
    if (missing.length > 0)
      return `course regression (TASK-447) required by ${p} but missing on disk: ${missing.join(", ")}; cannot verify impact`;
    const problem = pushFocalLane({
      config: "playwright.task447.config.ts",
      specRels: ["task447-course-add-component.spec.ts"],
      command: COURSE_REGRESSION_COMMAND,
      triggerPath: `${p} (${detail})`,
      label: "course regression (TASK-447/466)",
    });
    if (problem) return problem;
    impact.courseWitnesses.push(COURSE_REGRESSION_COMMAND);
    return null;
  };

  // TASK-487: verified witness lane (bridge/E-014). Existence of
  // config+spec (its historic message) and --list discovery are
  // proven BEFORE emission via pushFocalLane; any failure escalates
  // to full (caller returns fallback()), never a silent drop.
  const pushWitnessLane = (witness, triggerPath) => {
    const command = focalLaneCommand(witness.config, witness.spec);
    if (seen.has(command)) return null;
    const required = [`frontend/${witness.config}`, `frontend/tests/${witness.spec}`];
    const missing = required.filter((f) => !existsSync(join(root, f)));
    if (missing.length > 0)
      return `bridge witness (${witness.config} :: ${witness.spec}) required by ${triggerPath} but missing on disk: ${missing.join(", ")}; cannot verify impact`;
    const problem = pushFocalLane({
      config: witness.config,
      specRels: [witness.spec],
      command,
      triggerPath,
      label: "bridge/E-014 witness (TASK-487)",
    });
    if (problem) return problem;
    impact.focalWitnesses.push(command);
    return null;
  };

  // TASK-607: verified witness targets for the change-kind lanes.
  // Declared-in-metadata is proven before any command is emitted;
  // any gap returns an escalation problem (caller -> fallback()).
  const pushTask607Targets = (kind, witnesses, triggerPath, label) => {
    const g = getGraph();
    if (!g)
      return `TASK-607 ${label} model unavailable (${graphProblem}); cannot verify ${kind} witnesses for ${triggerPath}; escalating to full`;
    for (const w of witnesses) {
      if (!declaresTestTarget(g, w.crate, w.target))
        return `TASK-607 ${label} witness ${w.crate}:${w.target} not declared in cargo metadata; cannot verify impact for ${triggerPath}; escalating to full`;
      const cmd = `${CARGO} -p ${w.crate} --test ${w.target} --locked`;
      // Record the lane even when the generic model already selected
      // the same command (dedup): the lane fired either way.
      push(w.crate === "editor-model" ? "L0" : "L1", cmd, `TASK-607 ${label}: ${triggerPath}`);
      if (!impact.task607[kind].includes(cmd)) impact.task607[kind].push(cmd);
    }
    return null;
  };

  // TASK-404: cargo metadata graph, loaded lazily (only crate src
  // changes need it) and at most once per plan. Load/parse/model
  // failures are recorded, never thrown into a focal leak.
  let graph = null;
  let graphProblem = null;
  let graphTried = false;
  const getGraph = () => {
    if (graphTried) return graph;
    graphTried = true;
    try {
      const meta = metadataLoader ? metadataLoader(root) : loadCargoMetadata(root);
      const g = buildImpactGraph(meta);
      if (g.problems.length > 0) graphProblem = g.problems[0];
      else graph = g;
    } catch (e) {
      graphProblem = `cargo metadata unavailable (${String(e?.message ?? e).split("\n")[0]})`;
    }
    return graph;
  };

  // TASK-404: cfg(feature = ...) references per changed crate, scanned
  // from the changed src files on disk. An unreadable (e.g. deleted)
  // changed file makes the feature impact unmodelable -> full.
  const cfgByCrate = new Map();
  const cfgFeaturesFor = (crate) => {
    if (cfgByCrate.has(crate)) return cfgByCrate.get(crate);
    const refs = new Set();
    let result = null;
    for (const p of norm) {
      const m = p.match(/^crates\/([\w-]+)\/src\/(.+)$/);
      if (!m || m[1] !== crate) continue;
      let content;
      try {
        content = readFileSync(join(root, p), "utf8");
      } catch {
        result = { problem: `changed src file unreadable; feature impact cannot be modelled: ${p}` };
        break;
      }
      for (const f of changedCfgFeatures(content)) refs.add(f);
    }
    if (!result) result = { refs: [...refs].sort() };
    cfgByCrate.set(crate, result);
    return result;
  };

  for (const p of norm) {
    if (isFallbackPath(p)) return fallback(`build/pipeline manifest changed: ${p}`);
    const crateMatch = p.match(/^crates\/([\w-]+)\/(src|tests)\/(.+)$/);
    if (crateMatch) {
      const [, crate, kind, rest] = crateMatch;
      cratesTouched.add(crate);
      if (kind === "tests") {
        // TASK-425: the changed test file must resolve to a target
        // declared in cargo metadata; filesystem presence alone
        // proves nothing, anything undeclared escalates to full.
        const g = getGraph();
        if (!g) return fallback(`cargo metadata test-target model unavailable: ${graphProblem}; test change: ${p}`);
        if (!g.crates.has(crate))
          return fallback(`crate ${crate} absent from cargo metadata workspace; cannot verify test target: ${p}`);
        if (rest.startsWith("support/")) {
          const known = metadataTestTargets(g, crate);
          if (known.length === 0)
            return fallback(`crate ${crate} declares no test targets in cargo metadata; shared support impact cannot be modelled: ${p}`);
          for (const t of known)
            push("L1", `${CARGO} -p ${crate} --test ${t} --locked`, `shared test support changed: ${p}`);
        } else {
          const target = rest.replace(/\.rs$/, "").split("/").pop();
          if (!declaresTestTarget(g, crate, target))
            return fallback(`changed test target ${crate}:${target} is not declared in cargo metadata; cannot verify impact: ${p}`);
          const level = crate === "editor-model" ? "L0" : "L1";
          push(level, `${CARGO} -p ${crate} --test ${target} --locked`, `test file changed: ${p}`);
        }
      } else {
        // TASK-607 AC3: a physics/text surface outside the exact
        // trigger sets is uncertain impact -> full (widen, never
        // silently narrow to the generic crate targets).
        {
          const base607 = p.split("/").pop() ?? "";
          const known607 = TEXTO_RUST_WITNESSES[p] || FISICA_TRIGGER_FILES.has(p) || ENTREGA_TRIGGER_FILES.has(p);
          if (!known607 && /physic|collision|localiz/i.test(base607))
            return fallback(`TASK-607 uncertain physics/text surface outside the exact trigger sets; widening to full: ${p}`);
        }
        // TASK-404: transitive model + features from cargo metadata.
        // Every uncertainty below returns fallback() before any of this
        // branch's steps can leak into the plan.
        const g = getGraph();
        if (!g) return fallback(`transitive impact model unavailable: ${graphProblem}; src change: ${p}`);
        if (!g.crates.has(crate))
          return fallback(`crate ${crate} absent from cargo metadata workspace; cannot verify transitive impact: ${p}`);
        const cfg = cfgFeaturesFor(crate);
        if (cfg.problem) return fallback(cfg.problem);
        const declared = Object.keys(g.crates.get(crate).features);
        const undeclared = cfg.refs.filter((f) => !declared.includes(f));
        if (undeclared.length > 0)
          return fallback(`unresolved feature(s) ${undeclared.join(", ")} referenced by changed src but not declared by ${crate} in cargo metadata: ${p}`);
        const expanded = expandFeatureSet(g, crate, cfg.refs);
        if (expanded.problems.length > 0)
          return fallback(`unresolved feature expansion for ${crate}: ${expanded.problems[0]}: ${p}`);
        const emptyExp = { same: new Set(), cross: new Map(), problems: [] };
        const defExp = declared.includes("default") ? expandFeatureSet(g, crate, ["default"]) : emptyExp;
        if (defExp.problems.length > 0)
          return fallback(`unresolved default-feature expansion for ${crate}: ${defExp.problems[0]}: ${p}`);
        const trans = transitiveDependents(g, crate);
        const transitiveOnly = [...trans.values()].filter((t) => t.distance > 1);
        if (cfg.refs.length > 0 && transitiveOnly.length > 0)
          return fallback(
            `feature-gated change in ${crate} has transitive-only dependent(s) ${transitiveOnly.map((t) => t.crate).sort().join(", ")}; their feature configuration cannot be resolved from cargo metadata --no-deps: ${p}`,
          );

        const level = crate === "editor-model" ? "L0" : "L1";
        const featureWitnesses = [];
        push(level, `${CARGO} -p ${crate} --lib --locked`, `src changed: ${p}`);

        // Own-crate witness for relevant features outside `default`
        // (plain --lib already enables the default expansion).
        const nonDefault = cfg.refs.filter((f) => !defExp.same.has(f));
        if (nonDefault.length > 0) {
          const cmd = `${CARGO} -p ${crate} --lib --features ${nonDefault.join(",")} --locked`;
          if (push(level, cmd, `feature witness: ${crate} feature(s) ${nonDefault.join(", ")} outside default, gated by changed src`))
            featureWitnesses.push(cmd);
        }

        // Capability witnesses (targets declared in cargo metadata;
        // undeclared witness = full, TASK-425 single source).
        for (const w of CAPABILITY_WITNESSES[crate] ?? []) {
          if (!declaresTestTarget(g, w.crate, w.target))
            return fallback(`capability witness target ${w.crate}:${w.target} not declared in cargo metadata; cannot verify impact: ${p}`);
          // Same-crate filtered witness is a subset of the full target
          // the generic loop below selects for this crate.
          if (w.filter && w.crate === crate) continue;
          const cmd = `${CARGO} -p ${w.crate} --test ${w.target} --locked${w.filter ? ` -- ${w.filter}` : ""}`;
          if (push("L1", cmd, `capability witness: ${w.crate} --test ${w.target}${w.filter ? ` (${w.filter})` : ""}`))
            impact.capabilityWitnesses.push(cmd);
        }

        // Gallery witness (corpus target declared in metadata; missing = full).
        if (GALLERY_WITNESS_CRATES.has(crate)) {
          if (!declaresTestTarget(g, "editor-application", "gallery_corpus"))
            return fallback(`gallery corpus target editor-application:gallery_corpus not declared in cargo metadata; cannot verify impact: ${p}`);
          const cmd = `${CARGO} -p editor-application --test gallery_corpus --locked`;
          if (push("L1", cmd, `gallery corpus witness: ${crate} exercised through the Gallery corpus (fixtures derived from gallery/*.gallery.json)`))
            impact.galleryWitnesses.push(cmd);
        }

        for (const t of metadataTestTargets(g, crate))
          push(level, `${CARGO} -p ${crate} --test ${t} --locked`, `src changed in ${crate}: ${p}`);
        // Curated dependent witnesses stay curated, but their targets
        // must still be declared in metadata (TASK-425): a renamed or
        // removed witness target escalates instead of emitting a
        // command cargo would reject.
        for (const w of DEPENDENT_WITNESSES[crate] ?? []) {
          const m = w.command.match(/-p (\S+) --test (\S+)/);
          if (!m || !declaresTestTarget(g, m[1], m[2]))
            return fallback(`dependent witness target ${m ? `${m[1]}:${m[2]}` : w.command} not declared in cargo metadata; cannot verify impact: ${p}`);
          push(w.level, w.command, w.reason);
        }

        // Direct + transitive dependent compile witnesses (cargo
        // metadata reverse graph, BFS distance in the reason).
        const sortedTrans = [...trans.values()].sort((a, b) => a.distance - b.distance || a.crate.localeCompare(b.crate));
        for (const t of sortedTrans) {
          const dep = t.crate;
          if (dep === crate) continue;
          push(
            "L1",
            `${CARGO} -p ${dep} --lib --locked`,
            t.distance === 1
              ? `direct dependent compile witness: ${dep} path-depends on ${crate} (cargo metadata)`
              : `transitive dependent compile witness (distance ${t.distance}): ${dep} transitively path-depends on ${crate} (cargo metadata)`,
          );
          // Direct-edge feature witness: features gated in the changed
          // src that this dependent's plain build would not enable
          // (edge disables default features, edge enables no explicit
          // feature, and the dependent's own default does not
          // re-enable the feature cross-crate).
          if (t.distance === 1 && cfg.refs.length > 0) {
            const enabled = new Set();
            let usesDefault = false;
            for (const e of g.dependents.get(crate).filter((x) => x.from === dep)) {
              for (const f of e.features) enabled.add(f);
              if (e.usesDefaultFeatures) usesDefault = true;
            }
            if (usesDefault) for (const f of defExp.same) enabled.add(f);
            const depDeclared = Object.keys(g.crates.get(dep).features);
            if (depDeclared.includes("default")) {
              const crossExp = expandFeatureSet(g, dep, ["default"]);
              if (crossExp.problems.length > 0)
                return fallback(`unresolved default-feature expansion for dependent ${dep}: ${crossExp.problems[0]}: ${p}`);
              for (const c of crossExp.cross.values()) if (!c.weak && c.crate === crate) enabled.add(c.feature);
            }
            const missing = cfg.refs.filter((f) => !enabled.has(f));
            if (missing.length > 0) {
              const cmd = `${CARGO} -p ${dep} --lib --features ${missing.map((f) => `${crate}/${f}`).join(",")} --locked`;
              if (push("L1", cmd, `feature witness: ${dep} builds ${crate} without ${missing.join(", ")} by default; changed src is gated by it`))
                featureWitnesses.push(cmd);
            }
          }
        }
        if (crate === "examples-bevy-harness") {
          if (!declaresTestTarget(g, crate, "offscreen_render"))
            return fallback(`offscreen witness target ${crate}:offscreen_render not declared in cargo metadata; cannot verify impact: ${p}`);
          push("L2", `${CARGO} -p examples-bevy-harness --test offscreen_render --locked -- --ignored`, "harness src changed: offscreen witness is ignored-gated");
        }

        impact.crates[crate] = {
          transitiveDependents: sortedTrans.map((t) => ({ crate: t.crate, distance: t.distance })),
          declaredFeatures: declared,
          cfgFeatures: cfg.refs,
          relevantFeatures: [...expanded.same].sort(),
          crossFeatures: [...expanded.cross.keys()].sort(),
          featureWitnesses,
        };
        // TASK-466: exact Rust nodes of the Add Component route
        // (command definition, add_component service, kernel
        // processor, dispatch/snapshot bindings) also select the
        // course regression; every other Rust change does not.
        if (COURSE_ROUTE_RUST.has(p)) {
          const problem = pushCourseRegression(p, `Rust Add Component route changed: ${p}`);
          if (problem) return fallback(problem);
        }
        // TASK-607 change-kind lanes (additive on the generic model
        // above; each witness proven declared in metadata first).
        if (TEXTO_RUST_WITNESSES[p]) {
          const problem = pushTask607Targets("texto", TEXTO_RUST_WITNESSES[p], p, "texto (diálogo, contratos sin pantalla)");
          if (problem) return fallback(problem);
        }
        if (FISICA_TRIGGER_FILES.has(p)) {
          const problem = pushTask607Targets(
            "fisica",
            [...FISICA_DIFFERENTIALS, ...HISTORICAL_CONTROLS],
            p,
            "física sin pantalla (ocho diferenciales + controles históricos)",
          );
          if (problem) return fallback(problem);
        }
        if (ENTREGA_TRIGGER_FILES.has(p)) {
          const problem = pushTask607Targets("entrega", ENTREGA_WITNESSES, p, "entrega (exportación limpia)");
          if (problem) return fallback(problem);
        }
      }
      continue;
    }
    // TASK-447: the course adapter/config are not specs themselves;
    // a change there selects the course regression spec (L3).
    if (
      p.startsWith("frontend/tests/course/") ||
      p === COURSE_CONFIG_PATH
    ) {
      const problem = pushCourseRegression(p, `course adapter/config changed: ${p}`);
      if (problem) return fallback(problem);
      continue;
    }
    // TASK-466: the course and TASK-442 sister specs select their
    // dedicated-config focal lanes (own port, one browser), never
    // the generic no-config spec lane below.
    if (p === COURSE_SPEC_PATH) {
      const problem = pushCourseRegression(p, `course spec changed: ${p}`);
      if (problem) return fallback(problem);
      continue;
    }
    // TASK-487: a spec change resolves the dedicated config that
    // declares it (derived above) and selects that lane — never the
    // generic no-config order, whose grep-filtered projects discover
    // zero tests for untagged focal specs (R10 probe: task455/459
    // listed 0). TASK-501: EVERY resolved pair is --list-verified
    // through pushFocalLane before emission (the R11-CI-02 probe
    // showed non-witness pairs claiming "really contains" with zero
    // discovery checks); a name/config mismatch, ambiguity, missing
    // spec or failed discovery escalates to full. Specs no dedicated
    // config declares keep the generic lane below, NAMED unverified
    // (declaration only — the plan claims no coverage for them).
    if (p.startsWith("frontend/tests/") && p.endsWith(".spec.ts")) {
      const resolved = resolveFocalConfig(root, p);
      if (resolved?.ambiguous)
        return fallback(`spec ${p} is claimed by multiple dedicated configs (${resolved.ambiguous.join(", ")}); cannot determine its containing config`);
      if (resolved?.mismatch)
        return fallback(`spec ${p} name/config mismatch: ${resolved.mismatch.join("; ")}; no dedicated config verifiably declares it, escalating to full`);
      if (resolved) {
        // TASK-513: identity is the canonical tests-relative path
        // (nested homonyms keep their directory); witness specs are
        // root files, so only an exact root rel matches one.
        const specRel = p.slice("frontend/tests/".length);
        const witness = WITNESS_BY_CONFIG.get(resolved.config);
        if (witness && witness.spec === specRel) {
          const problem = pushWitnessLane(witness, p);
          if (problem) return fallback(problem);
        } else {
          const command =
            resolved.via === "legacy-table"
              ? FOCAL_SPEC_LANES[`frontend/${resolved.config}`]
              : focalLaneCommand(resolved.config, specRel);
          const specRels =
            resolved.via === "legacy-table"
              ? [...command.matchAll(/tests\/([\w\-./]+\.spec\.ts)/g)].map((m) => m[1])
              : [specRel];
          const problem = pushFocalLane({
            config: resolved.config,
            specRels,
            command,
            triggerPath: p,
            label: "focal lane (TASK-487/501)",
            via: resolved.via,
          });
          if (problem) return fallback(problem);
        }
        continue;
      }
      focalUnverified.push({ config: null, spec: p, reason: "no dedicated config declares this spec; declaration only, discovery not checked, coverage NOT claimed" });
      push("L3", `cd frontend && npx playwright test ${p.slice("frontend/".length)}`, `Playwright spec changed: ${p} (UX-real level only; UNVERIFIED focal pair — no dedicated config declares it, coverage not claimed, TASK-501)`);
      continue;
    }
    // TASK-449: dedicated focal configs are not specs themselves; a
    // change there selects the focal lane (L3, outside quick).
    // TASK-487: witness configs go through the verified lane; other
    // dedicated configs (taskNNN, incl. wave specs added after the
    // table froze) derive their declared specs from disk.
    // TASK-501: table lanes and derived lanes are --list-verified
    // through pushFocalLane like every other focal pair (each spec
    // named in the lane command for table lanes).
    if (FOCAL_SPEC_LANES[p]) {
      const configBase = p.split("/").pop();
      const witness = WITNESS_BY_CONFIG.get(configBase);
      if (witness) {
        const problem = pushWitnessLane(witness, p);
        if (problem) return fallback(problem);
      } else {
        const command = FOCAL_SPEC_LANES[p];
        const specRels = [...command.matchAll(/tests\/([\w\-./]+\.spec\.ts)/g)].map((m) => m[1]);
        const problem = pushFocalLane({
          config: configBase,
          specRels,
          command,
          triggerPath: p,
          label: "focal spec lane (TASK-449/501)",
          via: "legacy-table",
        });
        if (problem) return fallback(problem);
      }
      continue;
    }
    if (/^frontend\/playwright\.task\d+\.config\.ts$/.test(p)) {
      const base = p.split("/").pop();
      if (!existsSync(join(root, p)))
        return fallback(`dedicated focal config ${p} is missing on disk; cannot determine its declared specs`);
      const specs = specsForConfig(root, base);
      if (specs.length === 0)
        return fallback(`dedicated focal config ${p} declares no spec on disk; cannot determine coverage`);
      for (const spec of specs) {
        const problem = pushFocalLane({
          config: base,
          // TASK-513: specsForConfig returns canonical rel paths;
          // the lane and the identity use them whole, never basename.
          specRels: [spec],
          command: focalLaneCommand(base, spec),
          triggerPath: p,
          label: "derived focal lane (TASK-487/501)",
        });
        if (problem) return fallback(problem);
      }
      continue;
    }
    if (p.startsWith("frontend/src/")) {
      push("L3", "cd frontend && npx tsc --noEmit && npm run lint", `frontend src changed: ${p}`);
      // TASK-399: node proofs exercise src modules headlessly; typecheck
      // alone never executes them. The bundle mirrors the quick gate.
      const proof = nodeProofStep(root);
      if (proof) push(proof.level, proof.command, `${proof.reason} (src changed: ${p})`);
      // TASK-404: rendered UI (.tsx) selection also picks its existing
      // functional witness (capabilities smoke under the smoke config).
      // Missing witness spec = uncertainty -> full, never a silent drop.
      // TASK-501: the smoke pair is --list-verified like every focal
      // lane before emission.
      if (p.endsWith(".tsx") && !p.includes(".test.")) {
        if (!existsSync(join(root, GUI_WITNESS_SPEC)))
          return fallback(`GUI source changed but functional witness frontend/tests/capabilities-smoke.spec.ts is missing; cannot verify impact: ${p}`);
        const problem = pushFocalLane({
          config: "playwright.smoke.config.ts",
          specRels: ["capabilities-smoke.spec.ts"],
          command: GUI_WITNESS_COMMAND,
          triggerPath: p,
          label: "GUI functional witness (TASK-404/501)",
        });
        if (problem) return fallback(problem);
        if (!impact.guiWitnesses.includes(GUI_WITNESS_COMMAND)) impact.guiWitnesses.push(GUI_WITNESS_COMMAND);
      }
      // TASK-466: every exact frontend node of the Add Component
      // route (button, handler, verifier/controller, gateway)
      // selects the course regression; .ts nodes get it here too,
      // not only rendered .tsx surfaces. Missing witness = full.
      if (COURSE_ROUTE_FRONTEND.has(p)) {
        const problem = pushCourseRegression(p, `Add Component route changed: ${p}`);
        if (problem) return fallback(problem);
      }
      // TASK-487: either bridge route file selects the E-014
      // availability witnesses (442/455/459), each once, verified
      // by --list; the course lane is not fired by bridge changes.
      if (BRIDGE_ROUTE_FILES.has(p)) {
        for (const witness of BRIDGE_WITNESSES) {
          const problem = pushWitnessLane(witness, p);
          if (problem) return fallback(problem);
        }
      }
      // TASK-607 AC2: dialog components select the import-dialog
      // graphical proof (full-config declared, --list-verified);
      // verification failure escalates to full, never drops.
      if (DIALOG_FRONTEND_FILES.has(p)) {
        const cmd = focalLaneCommand(DIALOG_SPEC.config, DIALOG_SPEC.spec);
        const problem = pushFocalLane({
          config: DIALOG_SPEC.config,
          specRels: [DIALOG_SPEC.spec],
          command: cmd,
          triggerPath: p,
          label: "TASK-607 texto: diálogo (import-dialog, prueba gráfica final)",
        });
        if (problem) return fallback(problem);
        if (!impact.task607.texto.includes(cmd)) impact.task607.texto.push(cmd);
      }
      continue;
    }
    if (p.startsWith("gallery/") && p.endsWith(".gallery.json")) {
      // TASK-399: the corpus target derives fixtures from the manifests
      // on disk (TASK-272); without a metadata-declared corpus target
      // the impact is unverifiable (TASK-425 single source).
      const g = getGraph();
      if (!g) return fallback(`cargo metadata test-target model unavailable: ${graphProblem}; gallery change: ${p}`);
      if (!declaresTestTarget(g, "editor-application", "gallery_corpus"))
        return fallback(`gallery corpus target editor-application:gallery_corpus not declared in cargo metadata; cannot verify impact: ${p}`);
      push("L1", `${CARGO} -p editor-application --test gallery_corpus --locked`, `gallery manifest changed: ${p} (corpus derives fixtures from disk)`);
      continue;
    }
    // TASK-607 AC2: the delivery wrapper itself selects the clean
    // export lane. Every other scripts/ path stays unknown -> full.
    if (p === "scripts/build-game.sh") {
      const problem = pushTask607Targets("entrega", ENTREGA_WITNESSES, p, "entrega (exportación limpia)");
      if (problem) return fallback(problem);
      continue;
    }
    if (p.startsWith("tools/")) {
      const tool = p.split("/")[1];
      if (tool === "wasm-build") push("L1", "node --test tools/wasm-build/wasm-build.test.mjs", `tool tests changed: ${p}`);
      else if (existsSync(join(root, "tools", tool, "package.json")))
        push("L1", `cd tools/${tool} && npm test`, `tool tests changed: ${p}`);
      else push("L1", INVENTORY_COMMAND, `tool path without own suite: ${p}`);
      continue;
    }
    if (p.endsWith(".md") || p.startsWith("docs/")) {
      push("L0", INVENTORY_COMMAND, `docs changed: ${p} (inventory re-check only, no product suites)`);
      continue;
    }
    return fallback(`unknown path kind (uncertainty): ${p}`);
  }

  if (cratesTouched.size > 2) return fallback(`changes span ${cratesTouched.size} crates; uncertainty falls back to full`);
  push("L0", INVENTORY_COMMAND, "suite inventory accompanies every selection");
  steps.sort((a, b) => a.level.localeCompare(b.level) || a.command.localeCompare(b.command));
  return {
    mode: "focal",
    reason: `${norm.length} changed path(s), ${cratesTouched.size} crate(s)`,
    revision: revision728,
    execution: planOnlyExecution,
    receipt,
    timings: timings607,
    impact,
    focal: focalSnapshot(focalDiscovered),
    steps,
  };
}

// TASK-728 (R26 b46): opt-in execution of a focal plan (see header).
// parsePlanCommand turns a plan command string into validated argv
// segments; anything outside the known shapes below is a problem and
// executePlan refuses the WHOLE plan (never a partial run of a
// tampered or stale plan). No shell is involved: argv segments run
// via spawnSync arrays and `cd` only changes the segment cwd.
const PLAN_ENV_PREFIX = "CARGO_TARGET_DIR=$PWD/target ";
const PLAN_NAME_RE = /^[A-Za-z0-9_][\w.-]*$/;
const PLAN_FEATURE_RE = /^[\w-]+(\/[\w-]+)?(,[\w-]+(\/[\w-]+)?)*$/;

function classifyCargoArgv(tokens) {
  let rest = null;
  if (tokens[0] === "bld" && tokens[1] === "rust" && tokens[2] === "cargo" && tokens[3] === "test") rest = tokens.slice(4);
  else if (tokens[0] === "cargo" && tokens[1] === "test") rest = tokens.slice(2);
  if (!rest) return null;
  const info = { crate: null, target: null, features: [], workspace: false, lib: false, doc: false, filter: null };
  let afterDashDash = false;
  for (let i = 0; i < rest.length; i++) {
    const tok = rest[i];
    if (afterDashDash) {
      if (!/^-{0,2}[\w][\w:.-]*$/.test(tok)) return { problem: `invalid test filter token "${tok}" after --` };
      info.filter = tok;
      continue;
    }
    if (tok === "--") { afterDashDash = true; continue; }
    if (tok === "-p") {
      const v = rest[++i];
      if (!v || !PLAN_NAME_RE.test(v)) return { problem: `-p requires a crate name, got "${v ?? ""}"` };
      info.crate = v;
      continue;
    }
    if (tok === "--test") {
      const v = rest[++i];
      if (!v || !PLAN_NAME_RE.test(v)) return { problem: `--test requires a target name, got "${v ?? ""}"` };
      info.target = v;
      continue;
    }
    if (tok === "--features") {
      const v = rest[++i];
      if (!v || !PLAN_FEATURE_RE.test(v)) return { problem: `--features requires a feature list, got "${v ?? ""}"` };
      info.features = v.split(",");
      continue;
    }
    if (tok === "--lib") { info.lib = true; continue; }
    if (tok === "--doc") { info.doc = true; continue; }
    if (tok === "--workspace") { info.workspace = true; continue; }
    if (tok === "--all-targets" || tok === "--locked" || tok === "--offline") continue;
    return { problem: `unknown cargo test flag "${tok}"` };
  }
  return {
    type: "cargo",
    crate: info.crate,
    target: info.target ?? (info.lib ? "lib" : info.doc ? "doc" : info.workspace ? "workspace" : "default"),
    features: info.features,
    filter: info.filter,
  };
}

function classifyPlanArgv(tokens, cwdRel) {
  const cargo = classifyCargoArgv(tokens);
  if (cargo?.problem) return cargo;
  if (cargo) return cargo;
  if (tokens[0] === "node" && tokens.length === 2 && tokens[1] === "tools/pipeline-inventory/inventory.mjs")
    return { type: "inventory" };
  if (
    tokens[0] === "node" && tokens[1] === "--test" && tokens.length === 3 &&
    /^tools\/[\w\-./]+\.test\.mjs$/.test(tokens[2]) && !tokens[2].split("/").includes("..")
  )
    return { type: "node-test", file: tokens[2] };
  if (
    tokens[0] === "node" && tokens[1] === "tools/pipeline-inventory/node-proofs.mjs" &&
    tokens.length === 4 && tokens[2] === "--profile" && PLAN_NAME_RE.test(tokens[3])
  )
    return { type: "node-proofs", profile: tokens[3] };
  if (tokens[0] === "npx" && tokens[1] === "playwright" && tokens[2] === "test") {
    if (cwdRel !== "frontend") return { problem: "playwright lane must run from frontend (cd frontend && ...)" };
    let config = null;
    const specs = [];
    for (const t of tokens.slice(3)) {
      if (t.startsWith("--config=")) {
        if (config) return { problem: "duplicate --config in playwright lane" };
        config = t.slice("--config=".length);
        if (!/^playwright[\w.-]*\.config\.ts$/.test(config)) return { problem: `invalid playwright config "${config}"` };
      } else if (/^tests\/[\w\-./]+\.spec\.ts$/.test(t) && !t.split("/").includes("..")) {
        specs.push(t.slice("tests/".length));
      } else return { problem: `unknown playwright argument "${t}"` };
    }
    if (specs.length === 0) return { problem: "playwright lane names no spec" };
    return { type: "playwright", config, specs };
  }
  if (tokens[0] === "npx" && tokens[1] === "tsc" && tokens[2] === "--noEmit" && tokens.length === 3)
    return { type: "static", argv: tokens.join(" ") };
  if (tokens[0] === "npm" && tokens[1] === "run" && tokens[2] === "lint" && tokens.length === 3)
    return { type: "static", argv: tokens.join(" ") };
  if (tokens[0] === "npm" && tokens[1] === "test" && tokens.length === 2)
    return { type: "static", argv: tokens.join(" ") };
  return { problem: `unknown command type/argv: ${tokens.join(" ")}` };
}

export function parsePlanCommand(command) {
  if (typeof command !== "string" || command.trim() === "")
    return { problems: ["empty or non-string plan command"], segments: [] };
  const problems = [];
  let rest = command.trim();
  let pendingEnv = false;
  if (rest.startsWith(PLAN_ENV_PREFIX)) {
    pendingEnv = true;
    rest = rest.slice(PLAN_ENV_PREFIX.length).trim();
  }
  if (/[;|><\n\r`$"'\\*?~#(){}[\]!]/.test(rest))
    problems.push("shell metacharacter outside the known CARGO_TARGET_DIR env prefix");
  if (rest.replaceAll("&&", "").includes("&"))
    problems.push("single & is not a known segment join (&& only)");
  if (problems.length > 0) return { problems, segments: [] };
  const segments = [];
  let cwdRel = null;
  for (const raw of rest.split("&&").map((s) => s.trim())) {
    if (raw === "") { problems.push("empty segment around &&"); continue; }
    const tokens = raw.split(/\s+/);
    if (tokens[0] === "cd") {
      if (tokens.length !== 2 || !/^(frontend|tools\/[\w-]+)$/.test(tokens[1])) {
        problems.push(`unknown cd target in segment: ${raw}`);
        continue;
      }
      cwdRel = tokens[1];
      segments.push({ kind: "cd", cwdRel });
      continue;
    }
    const classified = classifyPlanArgv(tokens, cwdRel);
    if (classified.problem) { problems.push(classified.problem); continue; }
    segments.push({
      kind: "argv",
      argv: tokens,
      cwdRel,
      env: pendingEnv ? { CARGO_TARGET_DIR: "$PWD/target" } : null,
      ...classified,
    });
    pendingEnv = false;
  }
  if (segments.length === 0 || segments[segments.length - 1].kind === "cd")
    problems.push("plan command has no argv segment after cd");
  if (!segments.some((s) => s.kind === "argv")) problems.push("plan command contains no executable segment");
  return { problems, segments };
}

export function validatePlanCommands(plan) {
  if (!plan || !Array.isArray(plan.steps) || plan.steps.length === 0)
    return { ok: false, problems: ["plan carries no steps to validate"], parsed: [] };
  const problems = [];
  const parsed = [];
  plan.steps.forEach((step, i) => {
    const p = parsePlanCommand(step?.command);
    parsed.push(p.segments);
    for (const problem of p.problems)
      problems.push(`step ${i} (${step?.level ?? "?"}): ${problem} — command: ${JSON.stringify(step?.command)}`);
  });
  return { ok: problems.length === 0, problems, parsed };
}

function coverageForStep(plan, segments) {
  const coverage = { types: [] };
  for (const seg of segments ?? []) {
    if (seg.kind !== "argv") continue;
    coverage.types.push(seg.type);
    if (seg.type === "cargo") {
      coverage.cargo = {
        crate: seg.crate ?? "workspace",
        target: seg.target,
        features: seg.features,
        ...(seg.filter ? { filter: seg.filter } : {}),
      };
    } else if (seg.type === "playwright") {
      const discovered = plan?.focal?.discovered ?? [];
      let total = 0;
      let allKnown = seg.config !== null;
      const unverifiedSpecs = [];
      for (const spec of seg.specs) {
        const hit = seg.config
          ? discovered.find((d) => canonicalConfigRel(d.config ?? "") === seg.config && canonicalSpecRel(d.spec ?? "") === spec)
          : null;
        if (hit) total += hit.tests ?? 0;
        else { allKnown = false; unverifiedSpecs.push(spec); }
      }
      coverage.playwright = {
        config: seg.config,
        specs: seg.specs,
        discoveredTests: allKnown ? total : null,
        ...(unverifiedSpecs.length > 0 ? { unverifiedSpecs } : {}),
      };
    } else if (seg.type === "inventory") coverage.inventory = { suite: "suite-inventory" };
    else if (seg.type === "node-test") coverage.nodeTest = { file: seg.file };
    else if (seg.type === "node-proofs") coverage.nodeProofs = { profile: seg.profile };
    else if (seg.type === "static") (coverage.static ??= []).push(seg.argv);
  }
  return coverage;
}
// Current revision identity for plan freshness: git HEAD plus the
// tree fingerprint from tools/pipeline-receipts/tree-key.sh (the ONLY
// fingerprint implementation; never recomputed here). Any capture
// failure returns head/treeKey null with the cause named.
export function captureCurrentRevision(root) {
  try {
    const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
    const treeKey = execFileSync("bash", [join(root, "tools", "pipeline-receipts", "tree-key.sh")], {
      cwd: root,
      encoding: "utf8",
    }).trim();
    if (!head || !treeKey) return { head: null, treeKey: null, problem: "empty HEAD/treeKey capture" };
    return { head, treeKey };
  } catch (e) {
    return {
      head: null,
      treeKey: null,
      problem: `current revision unavailable (${String(e?.stderr ?? e?.message ?? e).trim().split("\n")[0]})`,
    };
  }
}

// Default runner: execute the validated argv segments in order (no
// shell), stop the step at the first failing segment, and report
// that segment's exit status. Spawn errors surface as status null.
function runPlanStep(root, segments) {
  let cwdRel = null;
  let stdout = "";
  let stderr = "";
  for (const seg of segments) {
    if (seg.kind === "cd") { cwdRel = seg.cwdRel; continue; }
    const cwd = cwdRel ? join(root, cwdRel) : root;
    const env = { ...process.env, ...(seg.env ? { CARGO_TARGET_DIR: join(root, "target") } : {}) };
    const r = spawnSync(seg.argv[0], seg.argv.slice(1), { cwd, env, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
    stdout += r.stdout ?? "";
    stderr += r.stderr ?? "";
    if (r.error) return { status: null, stdout, stderr, error: String(r.error.message) };
    if (r.status !== 0) return { status: r.status ?? 1, stdout, stderr };
  }
  return { status: 0, stdout, stderr };
}

// Execute a previously produced plan (TASK-728). Refuses — verdict
// NOT_RUN, zero steps run, named refusals — when the plan is stale
// or unstamped against the current revision, when any command is
// outside the known argv shapes, or when a full-mode plan lacks the
// explicit allowFull opt-in. Otherwise every step runs through
// `runner(step, segments)` (injectable for tests; default is the
// argv runner above) and reports PASS/FAIL with exit code, duration
// and coverage; execution continues after a failing step so the
// report is complete. Verdict PASS requires >=1 step and all PASS.
// `currentRevision` defaults to captureCurrentRevision(root).
export function executePlan(root, plan, { allowFull = false, runner = null, currentRevision = undefined } = {}) {
  const refuse = (refusals) => ({
    ...plan,
    execution: {
      verdict: "NOT_RUN",
      executed: 0,
      total: Array.isArray(plan?.steps) ? plan.steps.length : 0,
      results: [],
      refusals,
      note: "TASK-728: nothing executed; a plan recommendation is never a PASS",
    },
  });
  if (!plan || typeof plan !== "object") return refuse(["plan is missing or not an object"]);
  const refusals = [];
  if (plan.mode !== "focal" && plan.mode !== "full")
    refusals.push(`unknown plan mode ${JSON.stringify(plan.mode)}; cannot execute`);
  if (plan.mode === "full" && !allowFull)
    refusals.push(
      "plan mode is full: executing the full workspace battery merely because impact is uncertain is refused (TASK-728 AC3); pass --allow-full explicitly or regenerate a focal plan. Mandatory Quick/Contracts/Full gates are unaffected",
    );
  const now = currentRevision === undefined ? captureCurrentRevision(root) : currentRevision;
  const rev = plan.revision;
  if (!rev?.head || !rev?.treeKey)
    refusals.push(
      "plan carries no complete revision stamp (head+treeKey); cannot validate it against the current revision — regenerate the plan at the current revision",
    );
  else if (!now?.head || !now?.treeKey)
    refusals.push(`current revision unavailable (${now?.problem ?? "no current revision supplied"}); cannot validate plan freshness`);
  else if (rev.head !== now.head || rev.treeKey !== now.treeKey)
    refusals.push(
      `stale plan: stamped head=${rev.head} treeKey=${rev.treeKey} differs from current head=${now.head} treeKey=${now.treeKey}; the plan predates the current revision — regenerate it (nothing executed)`,
    );
  const validation = validatePlanCommands(plan);
  if (!validation.ok) refusals.push(...validation.problems.map((p) => `invalid plan command: ${p}`));
  if (refusals.length > 0) return refuse(refusals);

  const run = runner ?? ((step, segments) => runPlanStep(root, segments));
  const results = [];
  plan.steps.forEach((step, i) => {
    const started = Date.now();
    let out;
    try {
      out = run(step, validation.parsed[i]);
    } catch (e) {
      out = { status: null, error: String(e?.message ?? e) };
    }
    const exitCode = typeof out?.status === "number" ? out.status : null;
    const tail = `${out?.stderr ?? ""}\n${out?.stdout ?? ""}`.trim().split("\n").filter(Boolean).slice(-3).join(" | ");
    results.push({
      level: step.level ?? null,
      command: step.command,
      status: exitCode === 0 ? "PASS" : "FAIL",
      exitCode,
      durationMs: Math.max(0, Date.now() - started),
      coverage: coverageForStep(plan, validation.parsed[i]),
      ...(out?.error ? { error: String(out.error) } : {}),
      ...(tail ? { outputTail: tail.slice(0, 500) } : {}),
    });
  });
  const verdict = results.length > 0 && results.every((r) => r.status === "PASS") ? "PASS" : "FAIL";
  return {
    ...plan,
    execution: {
      verdict,
      executed: results.length,
      total: results.length,
      results,
      refusals: [],
      note:
        verdict === "PASS"
          ? "TASK-728: every planned step executed and exited 0 (focal execution; mandatory Quick/Contracts/Full gates still required for certification)"
          : "TASK-728: at least one executed step failed; see results[].exitCode",
    },
  };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const root = resolve(pick("--root") ?? join(fileURLToPath(import.meta.url), "..", "..", ".."));
  const filesFlag = pick("--files");
  const valueFlags = ["--files", "--root", "--receipt-head", "--receipt-tree", "--plan-file"];
  const positional = args.filter((a, i) => !a.startsWith("--") && !valueFlags.includes(args[i - 1] ?? ""));
  const files = filesFlag ? filesFlag.split(",") : positional;
  const execute = args.includes("--execute");
  const planFile = pick("--plan-file");
  if (planFile) {
    let plan;
    try {
      plan = JSON.parse(readFileSync(resolve(root, planFile), "utf8"));
    } catch (e) {
      console.error(`TASK-728: cannot read plan file ${planFile} (${String(e?.message ?? e).split("\n")[0]}); nothing executed`);
      process.exit(2);
    }
    if (execute) {
      const report = executePlan(root, plan, { allowFull: args.includes("--allow-full") });
      console.log(JSON.stringify(report, null, 2));
      process.exit(report.execution.verdict === "PASS" ? 0 : report.execution.verdict === "FAIL" ? 1 : 2);
    }
    // Validation only: known argv shapes + revision freshness, no execution.
    const validation = validatePlanCommands(plan);
    const now = captureCurrentRevision(root);
    const fresh = Boolean(plan?.revision?.head && plan?.revision?.treeKey && now.head === plan.revision.head && now.treeKey === plan.revision.treeKey);
    console.log(
      JSON.stringify(
        {
          ...plan,
          execution: {
            verdict: "NOT_RUN",
            executed: 0,
            total: Array.isArray(plan?.steps) ? plan.steps.length : 0,
            results: [],
            commandValidation: { ok: validation.ok, problems: validation.problems },
            revisionFresh: fresh,
            note: "TASK-728: validation only (--plan-file without --execute); nothing executed, a recommendation is never a PASS",
          },
        },
        null,
        2,
      ),
    );
    process.exit(validation.ok && fresh ? 0 : 1);
  }
  // Fresh plan: when executing, capture the current revision once and
  // stamp the plan with it, so freshness validation compares the same
  // identity the execution runs against.
  const captured = execute ? captureCurrentRevision(root) : null;
  const plan = planSelection(root, files, {
    full: args.includes("--full"),
    head: captured?.head ?? pick("--receipt-head"),
    treeKey: captured?.treeKey ?? pick("--receipt-tree"),
  });
  if (execute) {
    const report = executePlan(root, plan, {
      allowFull: args.includes("--allow-full"),
      currentRevision: captured ?? undefined,
    });
    console.log(JSON.stringify(report, null, 2));
    process.exit(report.execution.verdict === "PASS" ? 0 : report.execution.verdict === "FAIL" ? 1 : 2);
  }
  console.log(JSON.stringify(plan, null, 2));
}
