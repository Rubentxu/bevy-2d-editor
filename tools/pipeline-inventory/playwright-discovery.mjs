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
// TASK-609 (L17-12): enumeration is grouped per (root, config) in
// one process — a single `playwright test --list` spawn per config
// serves every project/spec query against that config — and cached
// behind a content fingerprint (below). A failed enumeration is
// reported as `list-error` with a named cause; tests are never
// silently omitted. Cause separation (R17): a JSON-module import
// failure in Node 24 (`ERR_IMPORT_ATTRIBUTE_MISSING`, the TASK-522
// sampleLoader import before its import attribute) and a missing
// Cargo toolchain are different failures of different tools —
// `--list` never spawns Cargo, so neither is ever reported as the
// other (see listErrorCause).
//
// TASK-726 (R26 b47): the default contrast set is no longer the
// hardcoded domain+full pair — it is every config a pipeline
// actually executes (`gateExecutedConfigs`: disk configs intersected
// with configs named by a pipeline `playwright test` step), so the
// smoke/persistence/a11y/performance cohorts and the dedicated
// titular focal configs (own ports, hardcode origins) are discovery-
// checked by the same gate that executes them, with no second list
// to drift. Two honesty rules ride along: a grep-only project (no
// testMatch anywhere, e.g. persistence) declares the statically
// @tag-tagged specs — declaring every spec would report a permanent
// false mismatch; and a config declaring zero (project, file) pairs
// is `vacuous`, a mismatch, never a vacuous PASS. Case identity is
// semantic (`parseListJson().cases`: project::file::title path,
// multiset-compared by `compareCases`) so a before/after refactor
// proves the same cases run through the same projects — discovery
// identity, still never execution evidence.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { KNOWN_EXCLUDED, configProjects, listFiles, projectDeclarations, specCoverage } from "./spec-coverage.mjs";

// TASK-726: configs a pipeline executes (on disk AND named by a
// `playwright test --config=...` step in some pipeline). This is the
// default discovery set: the pipelines are the single source of
// truth for what runs, so a new titular/cohort config joins the
// contrast when its step lands, with no list to keep in sync here.
export function gateExecutedConfigs(root, cov = null) {
  const coverage = cov ?? specCoverage(root);
  return coverage.diskConfigs.filter((c) => coverage.referencedConfigs.has(c)).sort();
}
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
  // TASK-726: semantic case identity alongside the pair counts —
  // `project::file::suite path > spec title > test title` for every
  // listed test (multiset: duplicate titles keep their count). This
  // is what a before/after comparison (`compareCases`) differences,
  // so a config refactor must prove the same cases through the same
  // projects, not merely the same pair totals.
  const cases = [];
  const walk = (suites, path) => {
    for (const suite of suites ?? []) {
      const suitePath = [...path, suite.title ?? ""];
      for (const spec of suite.specs ?? []) {
        for (const t of spec.tests ?? []) {
          const file = spec.file ?? suite.file ?? "";
          const key = pairKey(t.projectName ?? "", file);
          pairs.set(key, (pairs.get(key) ?? 0) + 1);
          cases.push(`${key}::${[...suitePath, spec.title ?? "", t.title ?? ""].join(" > ")}`);
        }
      }
      walk(suite.suites, suitePath);
    }
  };
  walk(report.suites, []);
  cases.sort();
  return { pairs, cases, errors: report.errors ?? [] };
}

// Multiset difference of two semantic case lists (TASK-726): a case
// present before and absent after (or the reverse) is named, however
// many times it was listed. `identical` is the before/after claim a
// refactor must earn; discovery identity still never implies the
// cases were executed.
export function compareCases(beforeCases, afterCases) {
  const count = (list) => {
    const m = new Map();
    for (const c of list) m.set(c, (m.get(c) ?? 0) + 1);
    return m;
  };
  const before = count(beforeCases ?? []);
  const after = count(afterCases ?? []);
  const added = [];
  const removed = [];
  for (const [c, n] of after) for (let i = before.get(c) ?? 0; i < n; i++) added.push(c);
  for (const [c, n] of before) for (let i = after.get(c) ?? 0; i < n; i++) removed.push(c);
  added.sort();
  removed.sort();
  return { identical: added.length === 0 && removed.length === 0, added, removed };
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

// TASK-609: cause of a failed enumeration, named separately so one
// tool's absence/failure is never reported as another's. `--list`
// spawns only Playwright/Node: `cargo-missing` can therefore never
// be produced by a real listing (it is classified here only so a
// foreign/cargo-flavoured error text is still not conflated with a
// JSON import failure), while `json-import` is the Node 24 ESM
// import-attribute failure a spec's transitive JSON import produces.
export function listErrorCause(text) {
  const t = String(text ?? "");
  if (/playwright binary missing/.test(t)) return "playwright-missing";
  if (/ERR_IMPORT_ATTRIBUTE_MISSING|needs an import attribute of "type: json"|import attribute of "type: json"/.test(t))
    return "json-import";
  if (/\bcargo\b/i.test(t) && /ENOENT|not found|No such file|command not found/i.test(t)) return "cargo-missing";
  return "list-failure";
}

const sha256Text = (text) => createHash("sha256").update(text).digest("hex");
function hashFileIfPresent(path) {
  try {
    return sha256Text(readFileSync(path));
  } catch {
    return "missing";
  }
}
const bareConfig = (config) =>
  String(config).replace(/^\.\//, "").replace(/^frontend\//, "");

// Content fingerprint of everything a `--list` of this config can
// observe: the config itself, every spec and helper under
// frontend/tests, the frontend services a spec can import at
// collection time (sampleLoader/EditorGateway chain), the JSON
// inventory that chain imports, the dependency manifests and
// lockfile, and the Playwright binary stamp. Any change to a spec,
// a collection-time dependency, the lockfile or the configuration
// changes the fingerprint and invalidates the cached listing.
export function enumerationFingerprint(root, config) {
  const cfg = bareConfig(config);
  const parts = [`config:${cfg}:${hashFileIfPresent(join(root, "frontend", cfg))}`];
  for (const rel of ["frontend/package.json", "frontend/package-lock.json", "frontend/bundle-inventory.json"])
    parts.push(`${rel}:${hashFileIfPresent(join(root, rel))}`);
  let binStamp = "missing";
  try {
    const s = statSync(localPlaywrightBin(root));
    binStamp = `${s.size}:${s.mtimeMs}`;
  } catch {
    binStamp = "missing";
  }
  parts.push(`playwright-bin:${binStamp}`);
  for (const relDir of ["frontend/tests", "frontend/src/services"]) {
    let files = [];
    try {
      files = listFiles(join(root, relDir), ".ts");
    } catch {
      files = [];
    }
    for (const f of files) parts.push(`${relDir}/${f}:${hashFileIfPresent(join(root, relDir, f))}`);
  }
  return sha256Text(parts.join("\n"));
}

export function createEnumerationCache() {
  return { entries: new Map(), invocations: 0, hits: 0 };
}
export const sharedEnumerationCache = createEnumerationCache();
export function enumerationStats(cache = sharedEnumerationCache) {
  return { invocations: cache.invocations, hits: cache.hits, entries: cache.entries.size };
}

// Grouped lister: one underlying invocation per (root, config) per
// fingerprint, however many projects/specs are queried against that
// config in this process. Failures are cached under the same
// fingerprint (the caller still reports them as list-error every
// time); only a fingerprint change re-invokes the lister.
export function createCachedLister(root, lister, cache = sharedEnumerationCache) {
  return (config) => {
    const cfg = bareConfig(config);
    const key = `${root}::${cfg}`;
    const fingerprint = enumerationFingerprint(root, cfg);
    const hit = cache.entries.get(key);
    if (hit && hit.fingerprint === fingerprint) {
      cache.hits++;
      return hit.listed;
    }
    cache.invocations++;
    const listed = lister(cfg);
    cache.entries.set(key, { fingerprint, listed });
    return listed;
  };
}

export function cachedRealLister(root, config, cache = sharedEnumerationCache) {
  return createCachedLister(root, (c) => realLister(root, c), cache)(config);
}

function contrastOne(root, config, lister, cov) {
  const declarations = projectDeclarations(root, config);
  // TASK-726: a grep-only project (grep set, testMatch null in every
  // project of the config — persistence, the playwright.config.ts
  // lanes) declares the statically @tag-tagged specs, not every spec
  // on disk: Playwright discovers only tagged cases there by
  // construction, so the unfiltered declaration could only ever
  // report a false mismatch. Projects WITH a testMatch keep the
  // TASK-478 rule untouched (declared pair discovering zero cases
  // surfaces as zeroTests). The tag side is the same static tag
  // model specCoverage already trusts for coverage; a tagged spec
  // Playwright discovers nothing for still lands in zeroTests.
  const metas = new Map();
  for (const m of configProjects(root, config).projects) {
    if (!metas.has(m.name)) metas.set(m.name, m);
  }
  const expected = new Set();
  const declaredFiles = new Set();
  for (const p of declarations) {
    const meta = metas.get(p.name ?? null);
    const files =
      cov && p.grep && meta && meta.testMatch === null
        ? p.files.filter((f) => cov.tagsBySpec.get(f)?.has(p.grep))
        : p.files;
    for (const f of files) {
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
    const cause = listErrorCause(`${listed.stderr ?? ""}\n${listed.stdout ?? ""}`);
    return { config, state: "list-error", cause, detail: `exit ${listed.status} (cause=${cause}): ${tail}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0, vacuous: false };
  }
  let parsed;
  try {
    parsed = parseListJson(listed.stdout);
  } catch (err) {
    return { config, state: "list-error", cause: listErrorCause(err.message), detail: `unparseable --list JSON: ${err.message}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0, vacuous: false };
  }
  if (parsed.errors.length > 0) {
    const first = parsed.errors[0];
    const cause = listErrorCause(first.message ?? JSON.stringify(first));
    return { config, state: "list-error", cause, detail: `playwright errors (cause=${cause}): ${first.message ?? JSON.stringify(first)}`, zeroTests: [], unexpected: [], intentMissing: [], declaredPairs, discoveredPairs: 0, tests: 0, vacuous: false };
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
  // TASK-726: an empty declaration (zero pairs) discovering zero
  // cases is vacuous, not a PASS — pair equality over empty sets
  // must never read as coverage. (A tagged spec removed from every
  // project still surfaces via intentMissing above.)
  const vacuous = declaredPairs === 0;
  const ok = !vacuous && zeroTests.length === 0 && unexpected.length === 0 && intentMissing.length === 0;
  return {
    config,
    state: ok ? "discovered" : "mismatch",
    cause: null,
    detail: vacuous ? "declares 0 (project, file) pairs: vacuous/empty declaration discovers nothing by construction (discovery is not execution)" : "",
    zeroTests,
    unexpected,
    intentMissing: intentMissing.sort(),
    declaredPairs,
    discoveredPairs: discovered.size,
    tests,
    vacuous,
  };
}

// TASK-609: the default (real) route is the grouped fingerprinted
// cache — one spawn per config per fingerprint, shared with the
// focal selection route in this process. An injected lister keeps
// the historical direct contract (test doubles are not cached).
// `invocations` counts real spawns spent by this call so old/new
// routes compare by identifier lists (results) and spawn counts.
export function runContrast(root, configs = null, lister = null, cov = null, cache = sharedEnumerationCache) {
  const coverage = cov ?? specCoverage(root);
  // TASK-726: no explicit list = every gate-executed config.
  const targets = configs ?? gateExecutedConfigs(root, coverage);
  const before = enumerationStats(cache).invocations;
  let calls = 0;
  const effective =
    lister === null
      ? createCachedLister(root, (c) => realLister(root, c), cache)
      : (config) => {
          calls++;
          return lister(config);
        };
  const results = targets.map((config) => contrastOne(root, config, effective, coverage));
  const invocations = lister === null ? enumerationStats(cache).invocations - before : calls;
  return { results, ok: results.every((r) => r.state === "discovered"), invocations };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const rootArg = args.find((a) => !a.startsWith("--"));
  const root = rootArg ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
  const configs = args.filter((a) => a.startsWith("--config=")).map((a) => a.slice("--config=".length));
  console.log("playwright discovery contrast (TASK-478; default set TASK-726: every gate-executed config): --list discovery only, NOT execution (listed tests are reported skipped; PASS = declared pairs == discovered pairs)");
  const { results, ok, invocations } = runContrast(root, configs.length > 0 ? configs : null);
  let failed = false;
  for (const r of results) {
    if (r.state === "list-error") {
      failed = true;
      console.log(`LIST-ERROR ${r.config}: ${r.detail}`);
    } else if (r.state === "mismatch") {
      failed = true;
      console.log(`MISMATCH ${r.config}: declared ${r.declaredPairs} pairs, discovered ${r.discoveredPairs} pairs / ${r.tests} tests (discovery only, not execution)${r.vacuous ? ` — VACUOUS: ${r.detail}` : ""}`);
      for (const k of r.zeroTests) console.log(`  ZERO-TESTS ${k} (declared, Playwright discovers nothing)`);
      for (const k of r.unexpected) console.log(`  UNEXPECTED ${k} (discovered, not declared by any project)`);
      for (const s of r.intentMissing) console.log(`  INTENT-MISSING ${s}`);
    } else {
      console.log(`DISCOVERED ${r.config}: declared ${r.declaredPairs} pairs == discovered ${r.discoveredPairs} pairs / ${r.tests} tests (execution not claimed)`);
    }
  }
  console.log(`enumeration invocations: ${invocations} playwright --list spawn(s) for ${results.length} config(s) (TASK-609 grouped cache; per-config identifiers above)`);
  if (failed) {
    console.log("discovery contrast: FAIL (see above; listing is not execution)");
    process.exit(1);
  }
  console.log("discovery contrast: PASS (declaration == discovery; execution not claimed)");
}
