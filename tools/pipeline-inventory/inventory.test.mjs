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
    },
    baseline.counts,
  );
  assert.deepEqual(failures, []);
});
