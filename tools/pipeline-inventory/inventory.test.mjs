// Tests for the suite inventory + impact selector (TASK-244, R11).
// Run: node --test tools/pipeline-inventory/inventory.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { inventory } from "./inventory.mjs";
import { planSelection } from "./selection.mjs";
import { compareCounts, BASELINE_PATH, GALLERY_CORPUS_WARM_BUDGET_S } from "./budget.mjs";
import { RUST_COHORT_PILOT, cohortCommand } from "./rust-cohorts.mjs";
import { existsSync } from "node:fs";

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
  write("frontend/tests/wired.spec.ts", "// @domain\n");
  write("frontend/tests/orphan.spec.ts", "// @domain\n");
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
  const bundle = plan.steps.find((s) => s.command.includes("esbuild"));
  assert.ok(bundle, "node-proof bundle step selected");
  assert.ok(bundle.command.includes("frontend/src/services/webmcp-adapter.test.ts"), "changed proof is bundled (repo-root entry, as the quick gate runs it; cwd-sensitive)");
  assert.ok(bundle.command.includes('node "$OUT/services/webmcp-adapter.test.js"'), "changed proof is executed");
  assert.ok(plan.steps.some((s) => s.command.includes("tsc --noEmit")), "typecheck stays");
});

test("TASK-399 crate src change selects dependent compile witnesses from Cargo.toml path deps", () => {
  const plan = planSelection(REPO, ["crates/editor-protocol/src/lib.rs"]);
  assert.equal(plan.mode, "focal");
  const commands = plan.steps.map((s) => s.command);
  // Direct path-dependents of editor-protocol (Cargo.toml evidence):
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
  const base = commandsOf(planSelection(root, files));
  assert.equal(planSelection(root, files).receipt.status, "not_checked");

  const receiptDir = join(root, "target/pipeline-receipts");
  mkdirSync(receiptDir, { recursive: true });
  const receiptPath = join(receiptDir, "quick.json");
  const quickChecks = ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"];
  const writeReceipt = (v) => writeFileSync(receiptPath, typeof v === "string" ? v : JSON.stringify(v));
  const opts = { head: "h1", treeKey: "t1" };

  writeReceipt({ head: "h1", treeKey: "t1", source: "pipelines/ci/quick.pipeline.kts", checks: quickChecks });
  let plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "valid");
  assert.deepEqual(commandsOf(plan), base, "a valid receipt removes no step; gates stay intact");

  writeReceipt({ head: "h1", treeKey: "OTHER", source: "pipelines/ci/quick.pipeline.kts", checks: quickChecks });
  plan = planSelection(root, files, opts);
  assert.equal(plan.receipt.status, "stale");
  assert.deepEqual(commandsOf(plan), base);

  writeReceipt({ head: "h1", treeKey: "t1", source: "pipelines/ci/quick.pipeline.kts", checks: ["inventory"] });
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
