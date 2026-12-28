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
// TASK-727 (R26-24): gate-leg measurements are per-check metric
// samples in the shared receipt-contract shape ({check, status,
// durationS, memoryMaxRssKb, profile, coldWarm, environment}):
// memory comes from /usr/bin/time -v when that binary exists and is
// null (never fabricated) otherwise; environment records
// platform/arch/node/git and the 1-minute load average at sample
// start, so interference is visible in the record instead of
// silently inflating walls. Gate variants are measured as
// alternating, isolated samples (counterbalanced cold/warm order;
// every cold sample gets its own fresh mktemp CARGO_TARGET_DIR,
// removed afterwards; samples run strictly sequentially — the
// concurrency default stays the runner's, unchanged, until runner
// evidence says otherwise). All aggregation (median/p95 over PASS
// samples, FAIL/NOT_RUN counted but excluded from distributions)
// goes through the single aggregator in receipt-contract.mjs
// (aggregateCheckMetrics); this module only measures and adapts.
// The Quick objectives are unchanged: the 30 s warm budget top here
// and the <=15 s warm / <=60 s cold objectives in
// quick.pipeline.kts are not revised by this task.
//
// Usage:
//   node tools/pipeline-inventory/budget.mjs [--check]
//   node tools/pipeline-inventory/budget.mjs --write-baseline [--gate] [--samples <1..10>]
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { loadavg, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { inventory } from "./inventory.mjs";
import { isEntrypointMain } from "./node-proofs.mjs";
import { aggregateCheckMetrics } from "../pipeline-receipts/receipt-contract.mjs";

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

// TASK-727: one timed-spawn path for every measured leg. When
// /usr/bin/time exists the child runs under `time -v` and its
// maximum resident set size is parsed from stderr; otherwise
// memoryMaxRssKb stays null (declared not-observable here — Node's
// spawnSync exposes no rusage). Exit status is the child's in both
// paths (/usr/bin/time propagates it).
const TIME_BIN = existsSync("/usr/bin/time") ? "/usr/bin/time" : null;

export function spawnTimed(cmd, args, { cwd, env, maxBuffer } = {}) {
  const useTime = TIME_BIN !== null;
  const start = performance.now();
  const res = spawnSync(useTime ? TIME_BIN : cmd, useTime ? ["-v", cmd, ...args] : args, {
    cwd,
    encoding: "utf8",
    ...(env ? { env } : {}),
    ...(maxBuffer ? { maxBuffer } : {}),
  });
  const wallS = Math.round(((performance.now() - start) / 1000) * 1000) / 1000;
  let memoryMaxRssKb = null;
  if (useTime && typeof res.stderr === "string") {
    const m = res.stderr.match(/Maximum resident set size \([^)]*\):\s*(\d+)/);
    if (m) memoryMaxRssKb = Number(m[1]);
  }
  return {
    wallS,
    exit: res.status,
    memoryMaxRssKb,
    memoryObservable: memoryMaxRssKb !== null,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
  };
}

function timedNode(args, root) {
  const r = spawnTimed(process.execPath, args, { cwd: root });
  return {
    wallS: r.wallS,
    exit: r.exit,
    status: r.exit === 0 ? "PASS" : "FAIL",
    memoryMaxRssKb: r.memoryMaxRssKb,
    memoryObservable: r.memoryObservable,
  };
}

function timedQuickGate(root, targetDir) {
  const r = spawnTimed("bld", ["rust", "pipelinek", "run", "pipelines/ci/quick.pipeline.kts"], {
    cwd: root,
    env: { ...process.env, CARGO_TARGET_DIR: targetDir },
    maxBuffer: 64 * 1024 * 1024,
  });
  const ok = r.exit === 0 && /Pipeline finished with SUCCESS/.test(r.stdout + r.stderr);
  return {
    wallS: r.wallS,
    exit: r.exit,
    success: ok,
    status: ok ? "PASS" : "FAIL",
    memoryMaxRssKb: r.memoryMaxRssKb,
    memoryObservable: r.memoryObservable,
  };
}

function timedGalleryCorpus(root) {
  const r = spawnTimed(
    "bld",
    ["rust", "cargo", "test", "-p", "editor-application", "--test", "gallery_corpus", "--locked"],
    {
      cwd: root,
      env: { ...process.env, CARGO_TARGET_DIR: join(root, "target") },
      maxBuffer: 64 * 1024 * 1024,
    },
  );
  return {
    wallS: r.wallS,
    exit: r.exit,
    status: r.exit === 0 ? "PASS" : "FAIL",
    memoryMaxRssKb: r.memoryMaxRssKb,
    memoryObservable: r.memoryObservable,
  };
}

let cachedGitVersion = null;
export function sampleEnvironment() {
  if (cachedGitVersion === null) {
    const r = spawnSync("git", ["--version"], { encoding: "utf8" });
    cachedGitVersion = (r.stdout ?? "").trim() || "unavailable";
  }
  return {
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    git: cachedGitVersion,
    load1: Math.round(loadavg()[0] * 100) / 100,
  };
}

// TASK-727: counterbalanced alternating plan — round order flips so
// a monotonic drift (warming caches, rising load) cannot systematically
// favour one variant. Pure; rounds bounded so a manual baseline run
// cannot accidentally launch an unbounded measurement campaign.
export function alternatingVariants(rounds) {
  if (!Number.isInteger(rounds) || rounds < 1 || rounds > 10) {
    throw new RangeError(`rounds must be an integer in 1..10, got ${rounds}`);
  }
  return Array.from({ length: rounds }, (_, i) => (i % 2 === 0 ? ["cold", "warm"] : ["warm", "cold"]));
}

// Adapter only: aggregation itself lives in the single aggregator
// (aggregateCheckMetrics in receipt-contract.mjs).
export function summarizeGateSamples(samples) {
  return aggregateCheckMetrics(
    (samples ?? []).map((s) => ({
      run: { profile: typeof s?.profile === "string" && s.profile.length > 0 ? s.profile : "quick" },
      checkMetrics: [s],
    })),
  );
}

// Measure the quick gate as alternating isolated samples: strictly
// sequential (never concurrent — measurement samples must not
// interfere with each other), each cold sample in its own fresh
// temp target dir removed right after, warm in the prebuilt
// $PWD/target. `runner(variant, targetDir)` is injectable for
// tests; the default runs the real gate through timedQuickGate.
// Returns { samples, cold, warm } where cold/warm are single-
// aggregator summaries (wallS kept as the median alias for the
// historical baseline field; success = every sample PASS).
export function measureGateLegs(root, { rounds = 3, runner } = {}) {
  const runSample = runner ?? ((variant, targetDir) => timedQuickGate(root, targetDir));
  const samples = [];
  for (const pair of alternatingVariants(rounds)) {
    for (const variant of pair) {
      const isCold = variant === "cold";
      const targetDir = isCold ? mkdtempSync(join(tmpdir(), "task727-quick-cold-")) : join(root, "target");
      try {
        const environment = sampleEnvironment();
        const raw = runSample(variant, targetDir);
        const durationRaw = typeof raw?.durationS === "number" ? raw.durationS : raw?.wallS;
        const success = typeof raw?.success === "boolean" ? raw.success : raw?.status === "PASS";
        samples.push({
          check: "quick-gate",
          status: success ? "PASS" : "FAIL",
          durationS:
            typeof durationRaw === "number" && Number.isFinite(durationRaw) && durationRaw >= 0
              ? Math.round(durationRaw * 1000) / 1000
              : null,
          memoryMaxRssKb:
            typeof raw?.memoryMaxRssKb === "number" && Number.isFinite(raw.memoryMaxRssKb) && raw.memoryMaxRssKb > 0
              ? Math.round(raw.memoryMaxRssKb)
              : null,
          profile: "quick",
          coldWarm: variant,
          environment,
          concurrency: null,
          exit: typeof raw?.exit === "number" ? raw.exit : null,
        });
      } finally {
        if (isCold) rmSync(targetDir, { recursive: true, force: true });
      }
    }
  }
  const groups = summarizeGateSamples(samples);
  const summarizeVariant = (variant) => {
    const g = groups.find((x) => x.coldWarm === variant) ?? null;
    const medianS = g?.duration?.medianS ?? null;
    return {
      wallS: medianS,
      success: g !== null && g.samples > 0 && g.statuses.FAIL === 0 && g.statuses.NOT_RUN === 0,
      medianS,
      p95S: g?.duration?.p95S ?? null,
      duration: g?.duration ?? null,
      memory: g?.memory ?? null,
      samples: g?.samples ?? 0,
      statuses: g?.statuses ?? { PASS: 0, FAIL: 0, NOT_RUN: 0 },
    };
  };
  return { cold: summarizeVariant("cold"), warm: summarizeVariant("warm"), samples };
}

// TASK-727: follow symlinks like the TASK-695 node-proofs launcher —
// Node resolves import.meta.url to the real path but keeps argv[1] as
// invoked, so the old string compare silently exited 0 (no output, no
// check) when budget.mjs was launched through a symlink.
const isMain = isEntrypointMain(process.argv[1], import.meta.url);
if (isMain) {
  const args = process.argv.slice(2);
  const root = join(fileURLToPath(import.meta.url), "..", "..", "..");
  const gitCommit = spawnSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).stdout.trim();

  if (args.includes("--write-baseline")) {
    let gateRounds = 3;
    if (args.includes("--samples")) {
      const rawSamples = args[args.indexOf("--samples") + 1];
      const n = Number(rawSamples);
      if (!Number.isInteger(n) || n < 1 || n > 10) {
        console.error(`budget: --samples must be an integer in 1..10, got '${rawSamples ?? ""}' (baseline NOT written)`);
        process.exit(1);
      }
      gateRounds = n;
    }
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
        "PKG_CONFIG_PATH shim passes through), recorded in docs/testing/pyramid.md (TASK-272); " +
        "TASK-727: legs also record status + memoryMaxRssKb (/usr/bin/time -v when present, " +
        "else null = not observable); --gate measures alternating isolated cold/warm samples " +
        "(--samples rounds, default 3; counterbalanced order, fresh cold dir per sample, " +
        "sequential) with per-sample environment (platform/arch/node/git/load1) and profile; " +
        "quickGate medians/p95 come from the single aggregator aggregateCheckMetrics " +
        "(tools/pipeline-receipts/receipt-contract.mjs) over PASS samples, FAIL counted, " +
        "concurrency default unchanged",
      budgets: { quickWarmMaxS: QUICK_WARM_BUDGET_S, galleryCorpusWarmMaxS: GALLERY_CORPUS_WARM_BUDGET_S },
      counts,
      legs,
    };
    if (args.includes("--gate")) {
      const gate = measureGateLegs(root, { rounds: gateRounds });
      baseline.quickGate = {
        coldS: gate.cold.medianS,
        coldSuccess: gate.cold.success,
        coldMedianS: gate.cold.medianS,
        coldP95S: gate.cold.p95S,
        coldSamples: gate.cold.samples,
        warmS: gate.warm.medianS,
        warmSuccess: gate.warm.success,
        warmMedianS: gate.warm.medianS,
        warmP95S: gate.warm.p95S,
        warmSamples: gate.warm.samples,
        warmWithinBudget:
          gate.warm.success && gate.warm.medianS !== null && gate.warm.medianS <= QUICK_WARM_BUDGET_S,
        rounds: gateRounds,
        samples: gate.samples,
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
