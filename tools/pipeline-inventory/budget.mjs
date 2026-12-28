// Test budget (TASK-262): versioned baseline + reproducible comparison for
// the suite inventory and the quick gate. Companion to inventory.mjs
// (TASK-244) and the TASK-243 quick-gate measurement method.
//
// Method (declared, same before/after):
//   - Counts come from inventory() in-process (no subprocess).
//   - Node legs (orphans/inventory CLIs, tool test suites) are timed by
//     spawning `node` and measuring wall time.
//   - Quick gate legs (--gate only, manual/supervisor step):
//     `bld rust pipelinek run pipelines/ci/quick.pipeline.kts`;
//     warm = CARGO_TARGET_DIR=$PWD/target with a prebuilt target dir;
//     cold = fresh mktemp CARGO_TARGET_DIR, removed afterwards.
//     Cross-checked with bash TIMEFORMAT during TASK-262 (pyramid.md).
//   - Budget: quick warm <= 30 s (TASK-334 measured basis: steady
//     warm legs sum ~5.6 s and the gate's warm failure-path wall
//     9.628 s; the top is ~3x that proxy to absorb loaded-machine
//     variance. The TASK-295 objective in quick.pipeline.kts stays
//     <=15 s warm / <=60 s cold). Cold has no hard budget: it is a
//     compile-cache property (TASK-243).
//   - Gallery corpus leg (TASK-272): wall time of the focal
//     `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p
//     editor-application --test gallery_corpus --locked` (warm =
//     prebuilt target; the contracts `gallery-corpus` stage runs the
//     same command). Budget: warm <= 30 s, an operational tripwire
//     against order-of-magnitude growth of the L1 corpus (no external
//     objective exists for this leg; measured warm at baseline below).
//
// Comparison contract (--check, the pipeline stage): FAIL when any orphan
// count is > 0, when any suite total drops below the baseline (coverage
// loss), or when specs covered drops. Growth is allowed and reported.
// TASK-291: `rustIgnoredUnwired` (#[ignore]d tests with no `--ignored`
// pipeline wiring, from inventory()) is capped at the baseline — the
// pre-existing deliberate manual lanes (regenerators, GPU probes) stay
// listed at their baseline count, but a new unwired ignored test fails.
// Exit 1 on failure, 0 otherwise. Baseline: budget-baseline.json.
// TASK-333: `providerIgnoredTotal` / `providerWired` /
// `providerExecutedInLastGate` / `providerNotRunInLastGate` (from
// inventory().rust.providerTests) are recorded in the baseline counts
// for visibility. Execution counts are per-machine receipt state
// (target/pipeline-receipts/contracts.json is gitignored build
// output: a fresh checkout has no receipt and reads 0 executed), so
// --check never gates on their magnitude — only on their internal
// consistency (executed + notRun == total) when all three are given.
//
// Usage:
//   node tools/pipeline-inventory/budget.mjs [--check]
//   node tools/pipeline-inventory/budget.mjs --write-baseline [--gate]
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { inventory } from "./inventory.mjs";

export const BASELINE_PATH = join(fileURLToPath(import.meta.url), "..", "budget-baseline.json");
export const QUICK_WARM_BUDGET_S = 30;
export const GALLERY_CORPUS_WARM_BUDGET_S = 30;

// TASK-666 (R24-14): cost-level map onto the EXISTING cohorts/stages.
// No new budget is created per level — five parallel budgets would
// contradict the two tops above. Each level names the pipeline stage
// that already owns it, the exact command, and which existing budget
// (if any) governs it. The full release validation stays mandatory:
// L4 is the release pipeline itself, never a focal substitute.
export const COST_LEVELS = [
  {
    level: "L0",
    name: "pure Rust math & model + inventory/node proofs",
    pipeline: "pipelines/ci/quick.pipeline.kts",
    stage: "suite-inventory, pipelines-validate, frontend-node-tests, editor-model-lib",
    command: "bld rust pipelinek run pipelines/ci/quick.pipeline.kts",
    budget: "quickWarmMaxS (QUICK_WARM_BUDGET_S=30 s warm; cold unbounded, compile-cache property)",
  },
  {
    level: "L1",
    name: "Bevy headless runtime (no window/GPU)",
    pipeline: "pipelines/gates/contracts.pipeline.kts",
    stage: "editor-model-tests, workspace-check, editor-application-tests, editor-bevy-tests, gallery-corpus",
    command: "bld rust cargo test -p editor-application --test gallery_corpus --locked (gallery leg)",
    budget: "galleryCorpusWarmMaxS=30 s for the gallery leg only; the rest is gate-green/red, no wall budget",
  },
  {
    level: "L2",
    name: "offscreen render / GPU probes (explicit --ignored only)",
    pipeline: "pipelines/ci/full.pipeline.kts",
    stage: "rust-workspace (examples-bevy-harness --ignored), composition-lab-slow",
    command: "bld rust cargo test -p examples-bevy-harness --release --locked -- --ignored",
    budget: "none (outside quick by construction: #[ignore]d, never in quick.pipeline.kts)",
  },
  {
    level: "L3",
    name: "Playwright real UX (browser cohorts)",
    pipeline: "pipelines/ci/full.pipeline.kts",
    stage: "playwright-cohort (smoke/domain/a11y/persistence/full + dedicated titular steps)",
    command: "bld e2e npx playwright test --config=<cohort>",
    budget: "none (outside quick by construction: no Playwright stage in quick)",
  },
  {
    level: "L4",
    name: "release candidate certification (full validation preserved)",
    pipeline: "pipelines/release/release.pipeline.kts",
    stage: "preflight, native-build, web-bundle, package, consumer-smoke, consumer-certification, release-promotion, checksums",
    command: "pipelinek run pipelines/release/release.pipeline.kts",
    budget: "none new (release gates on consumer-smoke/certification verdicts, not wall budgets)",
  },
];

export function currentCounts(root) {
  const inv = inventory(root);
  return {
    specsTotal: inv.specs.total,
    specsCovered: inv.specs.covered,
    rustTotal: inv.rust.total,
    toolsTotal: inv.tools.total,
    nodeTotal: inv.nodeTests.total,
    galleryTotal: inv.gallery.total,
    configsTotal: inv.configs.total,
    configsUnreferenced: inv.configs.unreferenced.length,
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
  };
}

// Pure comparison: returns failure strings (empty = within budget).
// A dropped total means a suite disappeared without an explicit decision:
// that is a coverage loss and fails, even if orphans stay at zero.
export function compareCounts(current, baselineCounts) {
  const failures = [];
  for (const [label, key] of [
    ["spec orphans", "specOrphans"],
    ["rust orphans", "rustOrphans"],
    ["tool orphans", "toolOrphans"],
    ["node orphans", "nodeOrphans"],
    ["gallery orphans", "galleryOrphans"],
  ]) {
    if (current[key] > 0) failures.push(`${label}: ${current[key]} (must be 0)`);
  }
  for (const key of ["specsTotal", "specsCovered", "rustTotal", "toolsTotal", "nodeTotal", "galleryTotal", "configsTotal"]) {
    if (current[key] < baselineCounts[key])
      failures.push(`${key}: ${current[key]} < baseline ${baselineCounts[key]} (coverage loss)`);
  }
  // A count above the baseline is newly unwired ignored coverage. An
  // absent key (older callers/tests) compares false and stays inert.
  if (current.rustIgnoredUnwired > baselineCounts.rustIgnoredUnwired)
    failures.push(
      `rustIgnoredUnwired: ${current.rustIgnoredUnwired} > baseline ${baselineCounts.rustIgnoredUnwired} (ignored tests without --ignored wiring)`,
    );
  // TASK-333: executed/notRun magnitudes are per-machine receipt
  // state and never gate; only an internally inconsistent split
  // (executed + notRun != total) is a failure. Absent keys (older
  // callers/tests) stay inert, like rustIgnoredUnwired above.
  if (
    current.providerIgnoredTotal !== undefined &&
    current.providerExecutedInLastGate !== undefined &&
    current.providerNotRunInLastGate !== undefined &&
    current.providerExecutedInLastGate + current.providerNotRunInLastGate !==
      current.providerIgnoredTotal
  )
    failures.push(
      `provider executed+notRun: ${current.providerExecutedInLastGate}+${current.providerNotRunInLastGate} != providerIgnoredTotal ${current.providerIgnoredTotal} (inconsistent provider accounting in receipt)`,
    );
  return failures;
}

function timedNode(args, root) {
  const start = performance.now();
  const res = spawnSync(process.execPath, args, { cwd: root, encoding: "utf8" });
  const wallS = (performance.now() - start) / 1000;
  return { wallS: Math.round(wallS * 1000) / 1000, exit: res.status };
}

function timedQuickGate(root, targetDir) {
  const start = performance.now();
  const res = spawnSync("bld", ["rust", "pipelinek", "run", "pipelines/ci/quick.pipeline.kts"], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, CARGO_TARGET_DIR: targetDir },
    maxBuffer: 64 * 1024 * 1024,
  });
  const wallS = (performance.now() - start) / 1000;
  const ok = res.status === 0 && /Pipeline finished with SUCCESS/.test(res.stdout + res.stderr);
  return { wallS: Math.round(wallS * 1000) / 1000, success: ok };
}

function timedGalleryCorpus(root) {
  const start = performance.now();
  const res = spawnSync(
    "bld",
    ["rust", "cargo", "test", "-p", "editor-application", "--test", "gallery_corpus", "--locked"],
    {
      cwd: root,
      encoding: "utf8",
      env: { ...process.env, CARGO_TARGET_DIR: join(root, "target") },
      maxBuffer: 64 * 1024 * 1024,
    },
  );
  const wallS = (performance.now() - start) / 1000;
  return { wallS: Math.round(wallS * 1000) / 1000, exit: res.status };
}

export function measureGateLegs(root) {
  const coldDir = mkdtempSync(join(tmpdir(), "task262-quick-cold-"));
  try {
    const cold = timedQuickGate(root, coldDir);
    const warm = timedQuickGate(root, join(root, "target"));
    return { cold, warm };
  } finally {
    rmSync(coldDir, { recursive: true, force: true });
  }
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const root = join(fileURLToPath(import.meta.url), "..", "..", "..");
  const gitCommit = spawnSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).stdout.trim();

  if (args.includes("--write-baseline")) {
    const counts = currentCounts(root);
    const legs = {
      "orphans.mjs": timedNode(["tools/pipeline-inventory/orphans.mjs"], root),
      "inventory.mjs": timedNode(["tools/pipeline-inventory/inventory.mjs"], root),
      "inventory.test.mjs": timedNode(["--test", "tools/pipeline-inventory/inventory.test.mjs"], root),
      "wasm-build.test.mjs": timedNode(["--test", "tools/wasm-build/wasm-build.test.mjs"], root),
      gallery_corpus: timedGalleryCorpus(root),
    };
    const baseline = {
      version: 1,
      task: "TASK-262+TASK-272",
      commit: gitCommit,
      method:
        "budget.mjs wall times; quick gate via bld rust pipelinek run pipelines/ci/quick.pipeline.kts; " +
        "warm = prebuilt $PWD/target, cold = fresh mktemp CARGO_TARGET_DIR removed afterwards; " +
        "bash TIMEFORMAT cross-check recorded in docs/testing/pyramid.md (TASK-262); " +
        "gallery corpus leg (TASK-272): CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p " +
        "editor-application --test gallery_corpus --locked (warm wall; caller env incl. any " +
        "PKG_CONFIG_PATH shim passes through), recorded in docs/testing/pyramid.md (TASK-272)",
      budgets: { quickWarmMaxS: QUICK_WARM_BUDGET_S, galleryCorpusWarmMaxS: GALLERY_CORPUS_WARM_BUDGET_S },
      counts,
      legs,
    };
    if (args.includes("--gate")) {
      const gate = measureGateLegs(root);
      baseline.quickGate = {
        coldS: gate.cold.wallS,
        coldSuccess: gate.cold.success,
        warmS: gate.warm.wallS,
        warmSuccess: gate.warm.success,
        warmWithinBudget: gate.warm.success && gate.warm.wallS <= QUICK_WARM_BUDGET_S,
      };
    }
    writeFileSync(BASELINE_PATH, JSON.stringify(baseline, null, 2) + "\n");
    console.log(`baseline written: ${BASELINE_PATH}`);
    console.log(JSON.stringify(baseline, null, 2));
  } else {
    const baseline = JSON.parse(readFileSync(BASELINE_PATH, "utf8"));
    const counts = currentCounts(root);
    const failures = compareCounts(counts, baseline.counts);
    console.log(`test budget: specs ${counts.specsCovered}/${counts.specsTotal}, rust ${counts.rustTotal}, tools ${counts.toolsTotal}, node ${counts.nodeTotal}, gallery ${counts.galleryTotal}, configs ${counts.configsTotal}, rust ignored-unwired ${counts.rustIgnoredUnwired}, opensandbox provider wired ${counts.providerWired}/${counts.providerIgnoredTotal} executed-in-last-gate ${counts.providerExecutedInLastGate} not-run ${counts.providerNotRunInLastGate} (receipt-derived, informational)`);
    console.log(`baseline: commit ${baseline.commit} counts ${JSON.stringify(baseline.counts)}`);
    if (failures.length > 0) {
      for (const f of failures) console.log(`BUDGET FAIL ${f}`);
      process.exit(1);
    }
    console.log("test budget: PASS (no orphans, no coverage loss vs baseline)");
  }
}
