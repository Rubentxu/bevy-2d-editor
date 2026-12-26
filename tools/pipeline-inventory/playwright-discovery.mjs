// Playwright discovery contrast (TASK-478, R9-J): compares the
// static inventory's declared (project, file) pairs for the Domain
// and Full cohort configs against what Playwright itself discovers
// via `playwright test --list --reporter=json`. The static model
// (spec-coverage.mjs) cannot see two failure modes the R10 probe
// demonstrated: a file still listed in a duplicated top-level
// testMatch after its removal from the project that runs it, and a
// grep tag surviving only in a comment while the real `tag:` option
// is gone. Both read "covered" statically and discover zero tests
// for real.
//
// Per config the contrast distinguishes three states, none of which
// is execution: `list-error` (Playwright exits nonzero, reports
// errors, or emits unparseable JSON), `zero-tests` (declared pairs
// Playwright discovers nothing for), and `discovered` (pairs with at
// least one listed test). A PASS here claims only that declaration
// and discovery agree; --list never runs a test (Playwright reports
// every listed test as skipped), so discovery is not execution
// evidence. Execution evidence remains the Full gate's cohort runs.
//
// `intent-missing` covers the removal mode pair-equality cannot
// see: a spec carrying a real grep tag of some project (domain
// chromium: @domain) that no project of the config declares and no
// pipeline step covers anywhere. Specs covered by another cohort
// (e.g. @domain-tagged files running whole in Full) are exempt —
// their tag is simply unused there.
//
// Runs outside Quick by design: it spawns Playwright per config
// (seconds each), so Quick keeps the subprocess-free static
// inventory. Wired in the Full gate (spec-inventory stage area) and
// exercised end-to-end by inventory.test.mjs when Playwright is
// installed. The lister is injectable for fixture tests.
//
// TASK-500 (R11-K): reproducible from a cold checkout. The real
// lister invokes ONLY the lockfile-installed local binary
// (frontend/node_modules/.bin/playwright, @playwright/test pinned
// by frontend/package-lock.json) — never `npx playwright`, which
// without a local install implicitly downloads an unpinned copy
// into the npx cache and still fails, because the cohort configs
// import `@playwright/test` itself (ERR_MODULE_NOT_FOUND on a
// cold tree; reproduced in an isolated temp checkout). The Full
// playwright-discovery stage now runs the bounded lock install
// (tools/npm-ci-if-stale.sh: `npm ci` from the lock on a cold or
// stale tree, key-match skip when warm) before listing. When the
// binary is absent the lister returns a status-1 diagnostic naming
// the missing path and the remedy — no implicit acquisition, no
// false PASS (the contrast reports list-error and exits nonzero).
// Browsers are NOT needed for --list (listing launches none); the
// chromium install stays in the playwright-cohort stage.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { KNOWN_EXCLUDED, projectDeclarations, specCoverage } from "./spec-coverage.mjs";

export const DEFAULT_CONFIGS = ["playwright.domain.config.ts", "playwright.full.config.ts"];
const pairKey = (project, file) => `${project}::${file}`;

// Pure JSON reduction: (projectName, file) -> listed test count.
// TASK-503: tolerate collection-time stdout noise. A spec may log at
// module/describe evaluation (e.g. task484's TASK484[artifact] line,
// added by TASK-502), which Playwright forwards to the --list stdout
// ahead of the JSON report. The report is the first line-anchored
// `{...}` block that parses; leading noise lines are skipped, and a
// text with no parseable block rethrows the original parse error so
// genuinely unparseable output still reads list-error.
// TASK-513 (R12-J, CI-C): a parseable block is not yet the report.
// A foreign JSON object (e.g. a collection log line) must not read
// as a valid empty listing (zero pairs, zero errors): the schema
// minimum of the real reporter output — an object whose `suites`
// and `errors` are both arrays — is validated before acceptance,
// and a schema-invalid candidate does not stop the noise scan (a
// log line starting with `{` ahead of the real report is skipped).
// No schema-valid candidate at all throws, so contrast and focal
// verification classify foreign/malformed output as list-error,
// never as discovered-zero. A genuinely empty real report
// (`suites: [], errors: []`) still parses to zero pairs.
function reportSchemaProblem(report) {
  if (!report || typeof report !== "object" || Array.isArray(report))
    return "invalid Playwright --list report schema: expected a JSON object report";
  if (!Array.isArray(report.suites))
    return "invalid Playwright --list report schema: suites must be an array (foreign or malformed report, not a valid empty listing)";
  if (!Array.isArray(report.errors))
    return "invalid Playwright --list report schema: errors must be an array (foreign or malformed report, not a valid empty listing)";
  return null;
}
export function parseListJson(text) {
  let report = null;
  let parseError = null;
  let schemaProblem = null;
  try {
    const candidate = JSON.parse(text);
    schemaProblem = reportSchemaProblem(candidate);
    if (!schemaProblem) report = candidate;
  } catch (err) {
    parseError = err;
  }
  if (report === null) {
    for (const m of text.matchAll(/^\{/gm)) {
      let candidate;
      try {
        candidate = JSON.parse(text.slice(m.index));
      } catch {
        // candidate was a log line starting with `{`; keep scanning
        continue;
      }
      const problem = reportSchemaProblem(candidate);
      if (!problem) {
        report = candidate;
        break;
      }
      schemaProblem ??= problem; // foreign/malformed block; keep scanning for the real report
    }
  }
  if (report === null) throw schemaProblem ? new Error(schemaProblem) : parseError;
  const pairs = new Map();
  const walk = (suites) => {
    for (const suite of suites ?? []) {
      for (const spec of suite.specs ?? []) {
        for (const t of spec.tests ?? []) {
          const key = pairKey(t.projectName ?? "", spec.file ?? suite.file ?? "");
          pairs.set(key, (pairs.get(key) ?? 0) + 1);
        }
      }
      walk(suite.suites);
    }
  };
  walk(report.suites);
  return { pairs, errors: report.errors ?? [] };
}

// The only Playwright this gate may run: the binary the lockfile
// install placed under frontend/node_modules/.bin. Same path the
// selector's focal guard checks (selection.mjs focalPairProblem).
export function localPlaywrightBin(root) {
  return join(root, "frontend", "node_modules", ".bin", "playwright");
}

export function realLister(root, config) {
  const bin = localPlaywrightBin(root);
  if (!existsSync(bin)) {
    // Cold tree / install never ran: say exactly what is missing
    // and how to fix it. Never fall back to npx (implicit,
    // unpinned acquisition) and never report a silent success.
    return {
      status: 1,
      stdout: "",
      stderr:
        `playwright binary missing: ${bin} does not exist (frontend dependencies not installed from package-lock.json). ` +
        `Install from the lock first: (cd frontend && bash ../tools/npm-ci-if-stale.sh), or 'npm ci' in frontend. ` +
        `No implicit download attempted.`,
    };
  }
  const res = spawnSync(bin, ["test", `--config=${config}`, "--list", "--reporter=json"], {
    cwd: join(root, "frontend"),
    encoding: "utf8",
    timeout: 180_000,
    maxBuffer: 64 * 1024 * 1024,
  });
  const spawnError = res.error ? `${res.error.message}\n` : "";
  return { status: res.status ?? 1, stdout: res.stdout ?? "", stderr: spawnError + (res.stderr ?? "") };
}

function contrastOne(root, config, lister, cov) {
  const declarations = projectDeclarations(root, config);
  const expected = new Set();
  const declaredFiles = new Set();
  for (const p of declarations) {
    for (const f of p.files) {
      expected.add(pairKey(p.name ?? "", f));
      declaredFiles.add(f);
    }
  }
  // TASK-501 (R11-L): every result carries the DECLARED pair count
  // beside the discovered one, so a receipt never conflates the
  // static declaration with --list discovery (and neither is ever
  // execution: listed tests are reported skipped by Playwright).
  const declaredPairs = expected.size;
  const listed = lister(config);
  if (listed.status !== 0) {
    const tail = (listed.stderr || listed.stdout || "").trim().split("\n").slice(-3).join(" | ");
    return { config, state: "list-error", detail: `exit ${listed.status}: ${tail}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0 };
  }
  let parsed;
  try {
    parsed = parseListJson(listed.stdout);
  } catch (err) {
    return { config, state: "list-error", detail: `unparseable --list JSON: ${err.message}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0 };
  }
  if (parsed.errors.length > 0) {
    const first = parsed.errors[0];
    return { config, state: "list-error", detail: `playwright errors: ${first.message ?? JSON.stringify(first)}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0 };
  }
  const discovered = new Set(parsed.pairs.keys());
  const zeroTests = [...expected].filter((k) => !discovered.has(k)).sort();
  const unexpected = [...discovered].filter((k) => !expected.has(k)).sort();
  const discoveredFiles = new Set([...discovered].map((k) => k.slice(k.indexOf("::") + 2)));
  const intentMissing = [];
  if (cov) {
    for (const p of declarations) {
      if (!p.grep) continue;
      for (const spec of cov.specs) {
        if (!cov.tagsBySpec.get(spec)?.has(p.grep)) continue;
        if (spec.split("/").pop() in KNOWN_EXCLUDED) continue;
        if (declaredFiles.has(spec) || discoveredFiles.has(spec)) continue;
        if (cov.coveredBy.has(spec)) continue; // runs whole in another cohort; tag unused there
        intentMissing.push(`${spec} (tagged @${p.grep}, declared in no project, covered nowhere)`);
      }
    }
  }
  const tests = [...parsed.pairs.values()].reduce((a, b) => a + b, 0);
  const ok = zeroTests.length === 0 && unexpected.length === 0 && intentMissing.length === 0;
  return { config, state: ok ? "discovered" : "mismatch", detail: "", zeroTests, unexpected, intentMissing: intentMissing.sort(), declaredPairs, discoveredPairs: discovered.size, tests };
}

export function runContrast(root, configs = DEFAULT_CONFIGS, lister = (config) => realLister(root, config), cov = null) {
  const coverage = cov ?? specCoverage(root);
  const results = configs.map((config) => contrastOne(root, config, lister, coverage));
  return { results, ok: results.every((r) => r.state === "discovered") };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const rootArg = args.find((a) => !a.startsWith("--"));
  const root = rootArg ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
  const configs = args.filter((a) => a.startsWith("--config=")).map((a) => a.slice("--config=".length));
  console.log("playwright discovery contrast (TASK-478): --list discovery only, NOT execution (listed tests are reported skipped; PASS = declared pairs == discovered pairs)");
  const { results, ok } = runContrast(root, configs.length > 0 ? configs : DEFAULT_CONFIGS);
  let failed = false;
  for (const r of results) {
    if (r.state === "list-error") {
      failed = true;
      console.log(`LIST-ERROR ${r.config}: ${r.detail}`);
    } else if (r.state === "mismatch") {
      failed = true;
      console.log(`MISMATCH ${r.config}: declared ${r.declaredPairs} pairs, discovered ${r.discoveredPairs} pairs / ${r.tests} tests (discovery only, not execution)`);
      for (const k of r.zeroTests) console.log(`  ZERO-TESTS ${k} (declared, Playwright discovers nothing)`);
      for (const k of r.unexpected) console.log(`  UNEXPECTED ${k} (discovered, not declared by any project)`);
      for (const s of r.intentMissing) console.log(`  INTENT-MISSING ${s}`);
    } else {
      console.log(`DISCOVERED ${r.config}: declared ${r.declaredPairs} pairs == discovered ${r.discoveredPairs} pairs / ${r.tests} tests (execution not claimed)`);
    }
  }
  if (failed) {
    console.log("discovery contrast: FAIL (see above; listing is not execution)");
    process.exit(1);
  }
  console.log("discovery contrast: PASS (declaration == discovery; execution not claimed)");
}
