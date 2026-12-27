// Suite inventory (TASK-244, R11; shared spec model TASK-262): every test
// suite in the repo must be executed by a PipelineK gate or carry an
// explicit, visible exclusion. Superset of orphans.mjs (which stays as the
// Playwright-spec check); both share spec-coverage.mjs. Companion
// capability-coverage.mjs (TASK-563) derives the capability x surface
// matrix from crates/editor-protocol/capabilities.json and contrasts it
// with nominal witnesses in these wired suites (see docs/testing/
// capability-coverage.md); it adds no second catalog and no gate.
//   - Playwright specs   frontend/tests/**/*.spec.ts
//   - Rust test targets  crates/*/tests/*.rs (+ crates with #[test] in src/)
//   - Tool test suites   tools/**/*.test.{ts,mjs}
//   - Frontend node tests frontend/src/**/*.test.ts (headless
//     tsc+node proofs, TASK-331; wired only by explicit full-path
//     invocation in a pipeline step)
//   - Gallery entries    gallery/*.gallery.json (executed by the
//     TASK-272 corpus: `cargo test -p editor-application --test gallery_corpus`)
//   - Playwright configs frontend/playwright*.config.ts (+ tests/*.playwright.config.ts)
// Coverage sources: explicit args in a pipeline step, or the workspace
// all-targets cargo step (full.pipeline.kts `rust-workspace`), or an
// explicit `-p <crate> --test <name>`; tool packages need `npm test`
// inside their own `dir(...)` block (TASK-292), non-package suites an
// explicit full-path invocation.
// Exit 1 on unexpected orphans. Known exclusions stay visible, never silent.
// TASK-291 (audit H2): target-level coverage is not test-level coverage
// for `#[ignore]`d tests — a target counts its ignored tests as wired
// only when some pipeline step runs them with `-- --ignored` (workspace,
// `-p <crate>` or `-p <crate> --test <name>` scoped). Unwired ignored
// tests are listed separately (`rust.ignoredUnwired`, own count) so a
// missing `--ignored` wiring is visible instead of silently "covered";
// budget.mjs caps that count at the baseline so new unwired ignored
// tests fail the budget gate.
// TASK-333: wiring is still not execution. For the OpenSandbox
// provider tests (editor-application code_mode + generators ignored
// tests) the inventory additionally derives, from the last contracts
// receipt (target/pipeline-receipts/contracts.json, TASK-326 format
// extended by TASK-333 with notRun[]), how many were EXECUTED in the
// last gate (`rust.providerTests.executedInLastGate`) versus wired
// (`rust.providerTests.wired`). A missing receipt, or a receipt with
// no provider information at all, counts as executed=0 — never does
// wired imply executed. NOT_RUN here does not fail the inventory:
// it is the visible local state when no sandbox URL is configured
// (the versioned lane scripts/opensandbox-provider-tests.sh runs
// them for real); only the older unwired/orphan failures exit 1.
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { KNOWN_EXCLUDED, specCoverage, listFiles } from "./spec-coverage.mjs";
import { PROFILES, profileProofs } from "./node-proofs.mjs";

export { KNOWN_EXCLUDED };

// TASK-292 (audit H3): a tools package is wired only when its own
// dir("<dir>") block runs `npm test`. Directory mention plus any
// `npm test` elsewhere in the pipelines (the archcheck stages) used to
// declare tools/docs-check covered while no stage ran its tests.
// String/comment contents are masked (length-preserving) so brace
// matching over dir blocks sees only real code braces; bodies are then
// sliced from the original text.
function maskStringsAndComments(text) {
  const out = text.split("");
  const blank = (i) => {
    if (out[i] !== "\n") out[i] = " ";
  };
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    const next = text[i + 1] ?? "";
    if (ch === "/" && next === "/") {
      while (i < text.length && text[i] !== "\n") blank(i++);
    } else if (ch === "/" && next === "*") {
      blank(i++);
      blank(i++);
      while (i < text.length && !(text[i] === "*" && text[i + 1] === "/")) blank(i++);
      if (i < text.length) {
        blank(i++);
        blank(i++);
      }
    } else if (ch === '"' && text.startsWith('"""', i)) {
      blank(i++);
      blank(i++);
      blank(i++);
      while (i < text.length && !text.startsWith('"""', i)) blank(i++);
      if (i < text.length) {
        blank(i++);
        blank(i++);
        blank(i++);
      }
    } else if (ch === '"') {
      blank(i++);
      while (i < text.length && text[i] !== '"') {
        if (text[i] === "\\") {
          blank(i++);
          if (i < text.length) blank(i++);
        } else blank(i++);
      }
      if (i < text.length) blank(i++);
    } else i++;
  }
  return out.join("");
}

function npmTestBlockDirs(text) {
  const masked = maskStringsAndComments(text);
  const dirs = new Set();
  for (const match of text.matchAll(/\bdir\(\s*"([^"]+)"\s*\)\s*\{/g)) {
    if (!masked.startsWith("dir(", match.index)) continue; // inside a string/comment
    const open = match.index + match[0].length - 1;
    let depth = 0;
    let close = -1;
    for (let i = open; i < masked.length; i++) {
      if (masked[i] === "{") depth++;
      else if (masked[i] === "}" && --depth === 0) {
        close = i;
        break;
      }
    }
    if (close < 0) continue;
    if (text.slice(open + 1, close).includes("npm test")) dirs.add(match[1].replace(/\/$/, ""));
  }
  return dirs;
}

// TASK-333: provider-test execution in the last contracts gate,
// derived from target/pipeline-receipts/contracts.json. The receipt
// is machine-local build output (target/, gitignored): absent or
// provider-silent receipts mean executed=0 (never inferred from
// wiring). notRun[] wins over checks[] when both claim the check
// (the TASK-333 receipt writer never emits both, but a hand-edited
// or half-old receipt must not upgrade NOT_RUN into executed).
function providerGateExecution(root, providerTotal) {
  const base = {
    executedInLastGate: 0,
    notRunInLastGate: providerTotal,
    lastGateStatus: "absent",
    receiptHead: null,
  };
  const receiptPath = join(root, "target", "pipeline-receipts", "contracts.json");
  if (!existsSync(receiptPath)) return base;
  let receipt;
  try {
    receipt = JSON.parse(readFileSync(receiptPath, "utf8"));
  } catch {
    return { ...base, lastGateStatus: "unparseable" };
  }
  const receiptHead = typeof receipt.head === "string" ? receipt.head : null;
  const entry = (Array.isArray(receipt.notRun) ? receipt.notRun : []).find(
    (e) => e && e.check === "opensandbox-provider-tests",
  );
  if (entry) {
    const executed = Math.max(
      0,
      Math.min(providerTotal, Number(entry.testsExecuted) || 0),
    );
    return {
      executedInLastGate: executed,
      notRunInLastGate: providerTotal - executed,
      lastGateStatus: String(entry.status ?? "not_run"),
      receiptHead,
    };
  }
  if (Array.isArray(receipt.checks) && receipt.checks.includes("opensandbox-provider-tests")) {
    return {
      executedInLastGate: providerTotal,
      notRunInLastGate: 0,
      lastGateStatus: "pass",
      receiptHead,
    };
  }
  return { ...base, lastGateStatus: "absent_from_receipt", receiptHead };
}

export function inventory(root) {
  const cov = specCoverage(root);
  const allText = cov.pipelineTexts.join("\n");

  // ── Playwright specs (shared coverage model) ──
  const coveredSpecs = new Set(cov.coveredBy.keys());
  const specOrphans = cov.specs.filter(
    (s) => !coveredSpecs.has(s) && !(s.split("/").pop() in KNOWN_EXCLUDED),
  );

  // ── Rust test targets ──
  const workspaceAllTargets = /cargo test --workspace/.test(allText);
  const workspaceIgnored = /cargo test --workspace[^\n"]*--\s+--ignored/.test(allText);
  const explicitRust = new Set();
  const explicitRustIgnored = new Set();
  for (const match of allText.matchAll(/cargo test -p ([\w-]+)([^\n"]*)/g)) {
    const crate = match[1];
    const rest = match[2];
    const namedTests = [...rest.matchAll(/--test ([\w-]+)/g)].map((t) => t[1]);
    for (const t of namedTests) explicitRust.add(`${crate}:${t}`);
    if (!/--test/.test(rest)) explicitRust.add(`${crate}:*`);
    if (rest.includes("--ignored")) {
      if (namedTests.length === 0) explicitRustIgnored.add(`${crate}:*`);
      else for (const t of namedTests) explicitRustIgnored.add(`${crate}:${t}`);
    }
  }
  // Line-anchored attribute count: `#[ignore]` / `#[ignore = "..."]`
  // at statement position only, so doc-comment mentions (`//! ...`)
  // never inflate the count (they are how the audit grep reached
  // 12+6 where the attribute counts are 11+5).
  const countIgnored = (text) => [...text.matchAll(/^\s*#\[ignore(?:\s*=|\s*\])/gm)].length;
  const cratesDir = join(root, "crates");
  const crateNames = readdirSync(cratesDir, { withFileTypes: true })
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort();
  const rustTargets = [];
  for (const crate of crateNames) {
    const testsPath = join(cratesDir, crate, "tests");
    if (existsSync(testsPath)) {
      for (const file of listFiles(testsPath, ".rs")) {
        if (file === "support/mod.rs") continue; // shared helper, exercised by its consumers
        const target = file.replace(/\.rs$/, "").split("/").pop();
        const ignored = countIgnored(readFileSync(join(testsPath, file), "utf8"));
        rustTargets.push({ id: `${crate}:${target}`, file: `crates/${crate}/tests/${file}`, ignored });
      }
    }
    const srcPath = join(cratesDir, crate, "src");
    if (existsSync(srcPath)) {
      let hasUnitTests = false;
      let ignored = 0;
      for (const f of listFiles(srcPath, ".rs")) {
        const text = readFileSync(join(srcPath, f), "utf8");
        if (/#\[test\]/.test(text)) hasUnitTests = true;
        ignored += countIgnored(text);
      }
      if (hasUnitTests) rustTargets.push({ id: `${crate}:lib`, file: `crates/${crate}/src`, ignored });
    }
  }
  const rustOrphans = rustTargets.filter(
    (t) =>
      !workspaceAllTargets &&
      !explicitRust.has(t.id) &&
      !explicitRust.has(`${t.id.split(":")[0]}:*`) &&
      !explicitRust.has(`${t.id.split(":")[0]}:${t.id.split(":")[1]}`),
  );
  // TASK-291: ignored tests in a target only run under `-- --ignored`
  // wiring scoped to that target (or its crate / the workspace). List
  // the rest separately with their own count instead of letting the
  // target-level verdict above claim them covered.
  const rustIgnoredUnwired = rustTargets
    .filter((t) => t.ignored > 0)
    .filter(
      (t) =>
        !workspaceIgnored &&
        !explicitRustIgnored.has(t.id) &&
        !explicitRustIgnored.has(`${t.id.split(":")[0]}:*`),
    )
    .map((t) => ({ file: t.file, ignored: t.ignored }));
  const rustIgnoredTests = rustTargets.reduce((sum, t) => sum + t.ignored, 0);
  // TASK-333: the OpenSandbox provider ignored tests as their own
  // category, split wired (pipeline text runs them --ignored) from
  // executed-in-last-gate (contracts receipt). The two code_mode /
  // generators targets are the provider contract (TASK-189/291);
  // other ignored tests keep the generic unwired listing above.
  const providerIds = new Set(["editor-application:code_mode", "editor-application:generators"]);
  const providerTargets = rustTargets.filter((t) => providerIds.has(t.id));
  const providerTotal = providerTargets.reduce((sum, t) => sum + t.ignored, 0);
  const providerFiles = new Set(providerTargets.map((t) => t.file));
  const providerUnwired = rustIgnoredUnwired
    .filter((t) => providerFiles.has(t.file))
    .reduce((sum, t) => sum + t.ignored, 0);
  const providerTests = {
    total: providerTotal,
    wired: providerTotal - providerUnwired,
    ...providerGateExecution(root, providerTotal),
  };

  // ── Tool test suites ──
  const toolTests = listFiles(join(root, "tools"), ".test.ts")
    .concat(listFiles(join(root, "tools"), ".test.mjs"))
    .map((f) => `tools/${f}`)
    .sort();
  const npmTestDirs = npmTestBlockDirs(allText);
  const toolOrphans = toolTests.filter((file) => {
    const dir = file.split("/").slice(0, 2).join("/"); // tools/<name>
    if (npmTestDirs.has(dir)) return false;
    // TASK-292: an npm package without `npm test` in its own dir block
    // stays an orphan even when another package's block runs npm test.
    // Suites without a package.json (pipeline-inventory, wasm-build)
    // have no npm test to run; they are wired only by an explicit
    // full-path invocation (`node --test tools/<suite>.test.mjs`).
    if (existsSync(join(root, dir, "package.json"))) return true;
    return !allText.includes(file);
  });

  // ── Gallery corpus (TASK-272) ──
  // Entries are discovered from gallery/*.gallery.json on disk (no
  // hand list). They are executed by the gallery_corpus test target,
  // which derives its fixtures from the same manifests; wiring means
  // some pipeline runs that target explicitly (the contracts
  // `gallery-corpus` stage). The full gate's workspace step also
  // executes the target, but only the explicit stage declares the
  // corpus wiring — removing it flags the entries here.
  const galleryDir = join(root, "gallery");
  const galleryFiles = existsSync(galleryDir)
    ? readdirSync(galleryDir)
        .filter((f) => f.endsWith(".gallery.json"))
        .sort()
    : [];
  const galleryWired = allText.includes("--test gallery_corpus");
  const galleryOrphans = galleryWired ? [] : galleryFiles.map((f) => `gallery/${f}`);

  // ── Frontend node test suites (TASK-331/TASK-403) ──
  // frontend/src/**/*.test.ts are headless node proofs run by the shared
  // runner (node-proofs.mjs). A proof is wired when a pipeline names its
  // full path, or invokes a runner profile that resolves to it.
  const frontendSrcDir = join(root, "frontend", "src");
  const nodeTestFiles = existsSync(frontendSrcDir)
    ? listFiles(frontendSrcDir, ".test.ts").map((f) => `frontend/src/${f}`)
    : [];
  const runnerWired = new Set(
    Object.keys(PROFILES)
      .filter((p) => allText.includes(`node-proofs.mjs --profile ${p}`) || allText.includes(`node-proofs.mjs --profile=${p}`))
      .flatMap((p) => profileProofs(p, root) ?? []),
  );
  const nodeOrphans = nodeTestFiles.filter((file) => !allText.includes(file) && !runnerWired.has(file));

  return {
    specs: { total: cov.specs.length, covered: coveredSpecs.size, orphans: specOrphans },
    rust: {
      total: rustTargets.length,
      orphans: rustOrphans.map((t) => t.file),
      ignoredTests: rustIgnoredTests,
      ignoredUnwired: rustIgnoredUnwired,
      providerTests,
    },
    tools: { total: toolTests.length, orphans: toolOrphans },
    nodeTests: { total: nodeTestFiles.length, orphans: nodeOrphans },
    gallery: { total: galleryFiles.length, orphans: galleryOrphans },
    configs: { total: cov.diskConfigs.length, unreferenced: cov.unreferencedConfigs },
  };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const root = process.argv[2] ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
  const inv = inventory(root);
  // TASK-501: this static count is DECLARATION (pipeline wiring), not
  // discovery or execution; --list discovery lives in
  // playwright-discovery.mjs (Full) and execution in the gate runs.
  console.log(`playwright specs: ${inv.specs.covered}/${inv.specs.total} declared covered by pipelines (static declaration; discovery/execution not claimed)`);
  console.log(`rust test targets: ${inv.rust.total} (${inv.rust.orphans.length} orphans)`);
  const unwiredIgnoredTests = inv.rust.ignoredUnwired.reduce((sum, t) => sum + t.ignored, 0);
  console.log(
    `rust ignored tests: ${inv.rust.ignoredTests} total; ${unwiredIgnoredTests} unwired in ${inv.rust.ignoredUnwired.length} targets (no --ignored wiring; listed below)`,
  );
  for (const t of inv.rust.ignoredUnwired) console.log(`  IGNORED-UNWIRED ${t.file} (${t.ignored} ignored tests)`);
  const prov = inv.rust.providerTests;
  console.log(
    `opensandbox provider tests: ${prov.total} ignored total; ${prov.wired} wired (--ignored in contracts); executed in last contracts gate (receipt target/pipeline-receipts/contracts.json): ${prov.executedInLastGate}; NOT_RUN in last gate: ${prov.notRunInLastGate} (status=${prov.lastGateStatus}${prov.receiptHead ? ` receipt head=${prov.receiptHead.slice(0, 12)}` : ""}; wired != executed, lane: scripts/opensandbox-provider-tests.sh)`,
  );
  console.log(`tool test suites: ${inv.tools.total} (${inv.tools.orphans.length} orphans)`);
  console.log(`frontend node test suites: ${inv.nodeTests.total} (${inv.nodeTests.orphans.length} orphans)`);
  console.log(`gallery entries: ${inv.gallery.total} (${inv.gallery.orphans.length} orphans)`);
  console.log(`playwright configs: ${inv.configs.total} (${inv.configs.unreferenced.length} unreferenced, info)`);
  for (const c of inv.configs.unreferenced) console.log(`  CONFIG-NOT-IN-PIPELINE ${c}`);
  let failed = false;
  for (const [kind, orphans] of [["spec", inv.specs.orphans], ["rust", inv.rust.orphans], ["tool", inv.tools.orphans], ["node test", inv.nodeTests.orphans], ["gallery", inv.gallery.orphans]]) {
    if (orphans.length > 0) {
      failed = true;
      console.log(`ORPHAN ${kind} suites (not executed anywhere): ${orphans.length}`);
      for (const o of orphans) console.log(`  ORPHAN ${o}`);
    }
  }
  if (failed) process.exit(1);
  console.log("suite inventory: PASS (every suite wired or explicitly excluded)");
}
