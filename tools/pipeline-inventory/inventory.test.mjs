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
import { compareCounts, BASELINE_PATH } from "./budget.mjs";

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

test("real repo inventory has no unexpected orphans", () => {
  const inv = inventory(REPO);
  assert.deepEqual(inv.specs.orphans, []);
  assert.deepEqual(inv.rust.orphans, []);
  assert.deepEqual(inv.tools.orphans, []);
  assert.ok(inv.specs.total >= 182 && inv.rust.total > 100 && inv.tools.total >= 7);
});

test("budget comparison passes on growth and identical counts", () => {
  const base = { specsTotal: 182, specsCovered: 181, rustTotal: 171, toolsTotal: 8, configsTotal: 69 };
  assert.deepEqual(compareCounts({ ...base, specOrphans: 0, rustOrphans: 0, toolOrphans: 0 }, base), []);
  assert.deepEqual(
    compareCounts(
      { ...base, specsTotal: 190, specsCovered: 189, rustTotal: 180, specOrphans: 0, rustOrphans: 0, toolOrphans: 0 },
      base,
    ),
    [],
    "new suites are allowed",
  );
});

test("budget comparison fails on coverage loss and on orphans", () => {
  const base = { specsTotal: 182, specsCovered: 181, rustTotal: 171, toolsTotal: 8, configsTotal: 69 };
  const dropped = compareCounts(
    { ...base, rustTotal: 170, specOrphans: 0, rustOrphans: 0, toolOrphans: 0 },
    base,
  );
  assert.ok(dropped.some((f) => f.includes("coverage loss")), JSON.stringify(dropped));
  const orphaned = compareCounts(
    { ...base, specOrphans: 1, rustOrphans: 0, toolOrphans: 0 },
    base,
  );
  assert.ok(orphaned.some((f) => f.includes("spec orphans")), JSON.stringify(orphaned));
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
      configsTotal: inv.configs.total,
      specOrphans: inv.specs.orphans.length,
      rustOrphans: inv.rust.orphans.length,
      toolOrphans: inv.tools.orphans.length,
    },
    baseline.counts,
  );
  assert.deepEqual(failures, []);
});
