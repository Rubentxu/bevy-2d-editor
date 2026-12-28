// Ignored-test inventory (TASK-736, R26 b49).
//
// Every Rust `#[ignore]` attribute is a test that no default cargo
// invocation runs. TASK-291/TASK-333 made wiring visible per target and
// separated wired from executed-in-last-gate, but a target-level count
// cannot say who owns a given ignored test, why it is ignored, what level
// it belongs to, which executable command runs it, or which external
// provider it needs. This module is that per-test inventory/ratchet:
//
//   - scanIgnored(root) discovers every line-anchored `#[ignore]` /
//     `#[ignore = "..."]` attribute under crates/ and resolves the test
//     function it decorates (doc-comment mentions never count).
//   - ignored-tests-inventory.json is the justification baseline: one
//     entry per ignored test with owner, reason, level, via (an executable
//     command that names the test), provider and gate. A new ignored test
//     without an entry fails `--check`; a stale entry (test no longer
//     ignored) also fails so the inventory only shrinks deliberately.
//   - Gate claims are checked against the real pipeline text: a
//     "contracts:..." or "full:..." gate must exist in that pipeline and
//     really carry the `--ignored` wiring; "manual" is explicit.
//   - Execution is reported from receipts, never inferred from wiring:
//     OpenSandbox provider tests read the TASK-333 provider receipt state
//     (checks[]/notRun[]) through inventory(); absence or NOT_RUN is
//     counted as NOT_RUN, never PASS. Lanes without an execution receipt
//     (full-only, manual) report NOT_RUN with wired=true/false.
//
// Usage:
//   node tools/pipeline-inventory/ignored-inventory.mjs [root]
//   node tools/pipeline-inventory/ignored-inventory.mjs [root] --check
//   node tools/pipeline-inventory/ignored-inventory.mjs [root] --json
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { listFiles } from "./spec-coverage.mjs";
import { inventory } from "./inventory.mjs";
import { isEntrypointMain } from "./node-proofs.mjs";

export const INVENTORY_REL = "tools/pipeline-inventory/ignored-tests-inventory.json";
export const SCHEMA_VERSION = 1;

export const ALLOWED_LEVELS = ["L1", "L2", "manual"];
export const ALLOWED_PROVIDERS = ["none", "opensandbox", "gpu", "audio-device"];
export const ALLOWED_GATES = [
  "contracts:opensandbox-provider-tests",
  "full:rust-workspace",
  "full:composition-lab-slow",
  "manual",
];

// Line-anchored attribute only: a doc-comment (//! / ///) or normal comment
// mentioning `#[ignore]` is not an attribute and never inflates the
// inventory (same rule as inventory.mjs).
const IGNORE_ATTR_RE = /^[ \t]*#\[ignore(?:\s*=\s*"([^"]*)")?\s*\]/gm;
const FN_RE = /\bfn\s+([A-Za-z0-9_]+)/;

/** Scan crates/**.rs files for ignored tests. Returns sorted [{file,line,test,reason,attribute}]. */
export function scanIgnored(root) {
  const cratesDir = join(root, "crates");
  if (!existsSync(cratesDir)) return [];
  const files = listFiles(cratesDir, ".rs").map((f) => `crates/${f}`);
  const found = [];
  for (const file of files) {
    const text = readFileSync(join(root, file), "utf8");
    IGNORE_ATTR_RE.lastIndex = 0;
    let match;
    while ((match = IGNORE_ATTR_RE.exec(text)) !== null) {
      const start = match.index;
      const line = text.slice(0, start).split("\n").length;
      const rest = text.slice(start + match[0].length);
      const fn = FN_RE.exec(rest);
      const test = fn ? fn[1] : "(unresolved)";
      found.push({
        file,
        line,
        test,
        reason: match[1] ?? "",
        attribute: match[0].trim(),
      });
    }
  }
  return found.sort((a, b) =>
    a.file === b.file ? a.line - b.line : a.file.localeCompare(b.file),
  );
}

export function readInventory(root) {
  const path = join(root, INVENTORY_REL);
  if (!existsSync(path)) return { present: false, data: null, parseError: null };
  try {
    const data = JSON.parse(readFileSync(path, "utf8"));
    return { present: true, data, parseError: null };
  } catch (error) {
    return { present: true, data: null, parseError: String(error?.message ?? error) };
  }
}

export function keyOf(entry) {
  return `${entry.file}::${entry.test}`;
}

/** Validate the inventory shape and each entry's justification fields. */
export function validateInventory(data) {
  const problems = [];
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return ["inventory is not a JSON object"];
  }
  if (data.schema_version !== SCHEMA_VERSION) {
    problems.push(`schema_version must be ${SCHEMA_VERSION}, got ${JSON.stringify(data.schema_version)}`);
  }
  if (!Array.isArray(data.entries)) {
    problems.push("entries must be an array");
    return problems;
  }
  const seen = new Set();
  data.entries.forEach((entry, index) => {
    const where = `entries[${index}]${entry && entry.file ? ` (${entry.file}::${entry.test ?? "?"})` : ""}`;
    if (!entry || typeof entry !== "object") {
      problems.push(`${where}: entry must be an object`);
      return;
    }
    for (const field of ["file", "test", "owner", "reason", "level", "via", "provider", "gate"]) {
      const value = entry[field];
      if (typeof value !== "string" || value.trim() === "") {
        problems.push(`${where}: missing/empty ${field}`);
      } else if (/^TODO$/i.test(value.trim())) {
        problems.push(`${where}: ${field} must not be a TODO placeholder`);
      }
    }
    if (typeof entry.level === "string" && !ALLOWED_LEVELS.includes(entry.level)) {
      problems.push(`${where}: level ${JSON.stringify(entry.level)} not in ${ALLOWED_LEVELS.join("/")}`);
    }
    if (typeof entry.provider === "string" && !ALLOWED_PROVIDERS.includes(entry.provider)) {
      problems.push(`${where}: provider ${JSON.stringify(entry.provider)} not in ${ALLOWED_PROVIDERS.join("/")}`);
    }
    if (typeof entry.gate === "string" && !ALLOWED_GATES.includes(entry.gate)) {
      problems.push(`${where}: gate ${JSON.stringify(entry.gate)} not in ${ALLOWED_GATES.join(", ")}`);
    }
    if (typeof entry.via === "string" && entry.via.trim() !== "") {
      if (!/^bld rust cargo test .* -- --ignored/.test(entry.via)) {
        problems.push(`${where}: via must be an executable ignored-test command (bld rust cargo test ... -- --ignored <test>)`);
      }
      if (typeof entry.test === "string" && !entry.via.includes(entry.test)) {
        problems.push(`${where}: via does not name the test ${entry.test}`);
      }
    }
    if (entry.gate === "manual" && entry.provider === "opensandbox") {
      problems.push(`${where}: opensandbox provider test cannot declare a manual gate (contracts lane owns it)`);
    }
    if (typeof entry.file === "string" && typeof entry.test === "string") {
      const key = keyOf(entry);
      if (seen.has(key)) problems.push(`${where}: duplicate inventory entry`);
      seen.add(key);
    }
  });
  return problems;
}

/** Difference between scanned ignored tests and the inventory baseline. */
export function diffInventory(scanned, entries) {
  const inventoryKeys = new Set((entries ?? []).map(keyOf));
  const scannedKeys = new Set(scanned.map(keyOf));
  const undocumented = scanned.filter((item) => !inventoryKeys.has(keyOf(item)));
  const orphans = (entries ?? []).filter((entry) => !scannedKeys.has(keyOf(entry)));
  return { undocumented, orphans };
}

function pipelineText(root, rel) {
  const path = join(root, rel);
  return existsSync(path) ? readFileSync(path, "utf8") : null;
}

/**
 * Verify every non-manual gate claim against the actual pipeline text.
 * A claim is accepted only when the named stage exists in that pipeline
 * and the pipeline carries the --ignored wiring (and, for the explicit
 * composition-lab-slow filters, the exact test name).
 */
export function validateGateClaims(root, entries) {
  const problems = [];
  const contracts = pipelineText(root, "pipelines/gates/contracts.pipeline.kts");
  const full = pipelineText(root, "pipelines/ci/full.pipeline.kts");
  for (const entry of entries ?? []) {
    if (entry.gate === "manual") continue;
    const where = `${keyOf(entry)}`;
    if (entry.gate === "contracts:opensandbox-provider-tests") {
      if (!contracts) {
        problems.push(`${where}: gate claims contracts stage but contracts.pipeline.kts is missing`);
        continue;
      }
      if (!contracts.includes('stage("opensandbox-provider-tests")')) {
        problems.push(`${where}: contracts stage "opensandbox-provider-tests" not found`);
      }
      const target = entry.file.endsWith("code_mode.rs")
        ? "code_mode"
        : entry.file.endsWith("generators.rs")
          ? "generators"
          : null;
      if (!target || !contracts.includes(`--test ${target}`) || !contracts.includes("-- --ignored")) {
        problems.push(`${where}: contracts opensandbox-provider-tests stage does not wire --ignored for ${target ?? entry.file}`);
      }
    } else if (entry.gate === "full:rust-workspace") {
      if (!full) {
        problems.push(`${where}: gate claims full stage but full.pipeline.kts is missing`);
        continue;
      }
      if (!full.includes('stage("rust-workspace")')) {
        problems.push(`${where}: full stage "rust-workspace" not found`);
      }
      if (!/cargo test -p examples-bevy-harness[^\n"]*--\s+--ignored/.test(full)) {
        problems.push(`${where}: full rust-workspace does not wire examples-bevy-harness --ignored`);
      }
    } else if (entry.gate === "full:composition-lab-slow") {
      if (!full) {
        problems.push(`${where}: gate claims full stage but full.pipeline.kts is missing`);
        continue;
      }
      if (!full.includes('stage("composition-lab-slow")')) {
        problems.push(`${where}: full stage "composition-lab-slow" not found`);
      }
      if (!full.includes(entry.test)) {
        problems.push(`${where}: full composition-lab-slow does not name filter ${entry.test}`);
      }
    }
  }
  return problems;
}

/**
 * Execution status per entry, derived only from evidence:
 *   - OpenSandbox provider lanes read inventory().rust.providerTests, which
 *     itself reads the contracts receipt checks[]/notRun[]. NOT_RUN or an
 *     absent receipt never counts as PASS.
 *   - full-only and manual lanes have no execution receipt in this repo;
 *     they report NOT_RUN with wired=true (wired in full) or wired=false,
 *     never PASS.
 */
export function executionStatuses(root, entries) {
  const inv = inventory(root);
  const provider = inv.rust.providerTests;
  const providerExecutedAll =
    provider.lastGateStatus === "pass" && provider.total > 0 && provider.executedInLastGate >= provider.total;
  return (entries ?? []).map((entry) => {
    const base = { key: keyOf(entry), gate: entry.gate, provider: entry.provider };
    if (entry.gate === "contracts:opensandbox-provider-tests") {
      const status = providerExecutedAll ? "PASS" : "NOT_RUN";
      return {
        ...base,
        wired: true,
        status,
        executed: status === "PASS",
        reason:
          status === "PASS"
            ? `contracts receipt attests execution (${provider.executedInLastGate}/${provider.total})`
            : `wired in contracts; NOT_RUN in last gate (${provider.executedInLastGate}/${provider.total} executed, lastGateStatus=${provider.lastGateStatus}${provider.receiptHead ? `, head=${provider.receiptHead.slice(0, 12)}` : ""})`,
      };
    }
    if (entry.gate.startsWith("full:")) {
      return {
        ...base,
        wired: true,
        status: "NOT_RUN",
        executed: false,
        reason: `wired in ${entry.gate}; full gate execution has no local receipt attestation`,
      };
    }
    return {
      ...base,
      wired: false,
      status: "NOT_RUN",
      executed: false,
      reason: "manual lane; no gate executes it",
    };
  });
}

/** Full check: shape + justification + scanned diff + gate claims + execution report. */
export function checkIgnoredInventory(root) {
  const scanned = scanIgnored(root);
  const stored = readInventory(root);
  const problems = [];
  let data = stored.data;
  if (!stored.present) {
    problems.push(`inventory missing: ${INVENTORY_REL}`);
    data = { schema_version: SCHEMA_VERSION, entries: [] };
  } else if (stored.parseError) {
    problems.push(`inventory unparseable: ${stored.parseError}`);
    data = { schema_version: SCHEMA_VERSION, entries: [] };
  }
  problems.push(...validateInventory(data));
  const entries = Array.isArray(data.entries) ? data.entries : [];
  const diff = diffInventory(scanned, entries);
  for (const item of diff.undocumented) {
    problems.push(
      `undocumented ignored test ${item.file}:${item.line} ${item.test} — add owner/reason/level/via/provider/gate to ${INVENTORY_REL}`,
    );
  }
  for (const entry of diff.orphans) {
    problems.push(`orphan inventory entry (test is no longer #[ignore]d): ${keyOf(entry)}`);
  }
  problems.push(...validateGateClaims(root, entries));
  const statuses = executionStatuses(root, entries);
  const summary = {
    scanned: scanned.length,
    documented: entries.length,
    pass: statuses.filter((s) => s.status === "PASS").length,
    notRun: statuses.filter((s) => s.status !== "PASS").length,
    wired: statuses.filter((s) => s.wired).length,
  };
  return { scanned, entries, diff, problems, statuses, summary };
}

function printReport(result) {
  const { summary, statuses, problems } = result;
  console.log(
    `ignored-inventory: ${summary.scanned} ignored tests; ${summary.documented} documented; ` +
      `wired=${summary.wired}; executed(PASS)=${summary.pass}; NOT_RUN=${summary.notRun} (NOT_RUN is never counted as PASS)`,
  );
  for (const s of statuses) {
    console.log(`  ${s.status} ${s.key} [gate=${s.gate} wired=${s.wired} provider=${s.provider}] ${s.reason}`);
  }
  if (problems.length > 0) {
    console.log(`  PROBLEMS (${problems.length}):`);
    for (const p of problems) console.log(`    - ${p}`);
  }
  console.log(
    problems.length === 0
      ? "ignored-inventory: OK (every #[ignore] justified and wired as declared)"
      : `ignored-inventory: FAIL (${problems.length} problem(s))`,
  );
}

function main() {
  const args = process.argv.slice(2);
  const json = args.includes("--json");
  const positional = args.find((a) => !a.startsWith("--"));
  const root = positional ?? join(import.meta.dirname, "..", "..");
  const result = checkIgnoredInventory(root);
  if (json) {
    console.log(JSON.stringify({ summary: result.summary, statuses: result.statuses, problems: result.problems }, null, 2));
  } else {
    printReport(result);
  }
  return result.problems.length > 0 ? 1 : 0;
}

if (isEntrypointMain(process.argv[1], import.meta.url)) {
  process.exit(main());
}
