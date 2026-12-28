// TASK-402: the single receipt-validation contract shared by every
// producer and consumer (check-quick-receipt.mjs CLI,
// check-receipt.mjs CLI, record-receipt.sh self-validation,
// scripts/backlog-close.mjs, tools/pipeline-inventory/selection.mjs).
// Before this module each consumer re-implemented the same equality
// rules inline (and backlog-close crashed on a JSON-null receipt).
//
// A receipt is valid iff ALL of these hold:
//   - it parses as a JSON object (not null/array/scalar),
//   - receipt.head === expected head,
//   - receipt.treeKey === expected treeKey,
//   - receipt.source === expected source (when one is required),
//   - receipt.run is a complete TASK-694 run identity (see
//     runIdentityProblems): present in EVERY valid receipt, with
//     headStart/headEnd === receipt.head, treeKeyStart/treeKeyEnd ===
//     receipt.treeKey, runId/profile/targetDir non-empty, run.source ===
//     receipt.source, sane startedAt/endedAt, and tool.git/tool.node
//     present. Old-format or identity-incomplete receipts are therefore
//     never a PASS for any consumer (backlog-close included), and an
//     expected runId, when supplied, must match too.
//   - receipt.checks[] contains every required check.
//   - TASK-727: when receipt.checkMetrics[] is present, every entry is
//     a well-formed per-check measurement (see checkMetricsProblems):
//     status PASS/FAIL/NOT_RUN coherent with checks[]/notRun[], a
//     duration for checks that ran (null only for NOT_RUN), memory
//     only when observable (null = not observed, never fabricated),
//     profile/coldWarm/environment when applicable. Metrics are
//     optional for validity (older receipts carry none); when present
//     they must be coherent, so a receipt cannot claim a PASS time
//     for a check it does not list as passed.
// Validation never throws and never passes on capture errors: missing,
// unreadable or unparseable files yield problems, not a PASS.
import { readFileSync } from "node:fs";

// TASK-694: intrinsic run-identity validation. A receipt must prove
// WHICH run executed it and that the run's start and end extremes
// describe the same HEAD+tree the receipt claims; a receipt without
// this identity (old format, tampered, or minted by a path that never
// captured a stamp) is incomplete evidence, never a PASS.
export function runIdentityProblems(receipt, { runId = null } = {}) {
  const problems = [];
  const bad = (message) => problems.push({ code: "run", message });
  const run = receipt && typeof receipt === "object" ? receipt.run : null;
  if (!run || typeof run !== "object" || Array.isArray(run)) {
    bad("receipt lacks run identity (run{} captured at gate start, TASK-694); re-run the gate to mint a run-stamped receipt");
    return problems;
  }
  const nonEmpty = (v) => typeof v === "string" && v.length > 0;
  if (!nonEmpty(run.runId)) bad("run identity incomplete: run.runId is missing");
  if (runId !== null && runId !== undefined && run.runId !== runId) {
    bad(`runId mismatch (receipt ${String(run.runId)} != expected ${String(runId)})`);
  }
  for (const field of ["headStart", "headEnd"]) {
    if (!nonEmpty(run[field])) {
      bad(`run identity incomplete: run.${field} is missing`);
    } else if (typeof receipt.head === "string" && run[field] !== receipt.head) {
      bad(`run.${field} (${run[field].slice(0, 12)}) != receipt head (${receipt.head.slice(0, 12)}); checks cannot be attributed across a HEAD change`);
    }
  }
  for (const field of ["treeKeyStart", "treeKeyEnd"]) {
    if (!nonEmpty(run[field])) {
      bad(`run identity incomplete: run.${field} is missing`);
    } else if (typeof receipt.treeKey === "string" && run[field] !== receipt.treeKey) {
      bad(`run.${field} (${run[field].slice(0, 12)}) != receipt treeKey (${receipt.treeKey.slice(0, 12)}); checks cannot be attributed across a tree change`);
    }
  }
  if (!nonEmpty(run.source) || run.source !== receipt.source) {
    bad(`run identity incomplete: run.source (${String(run.source)}) != receipt source (${String(receipt.source)})`);
  }
  if (!nonEmpty(run.profile)) bad("run identity incomplete: run.profile is missing");
  if (!nonEmpty(run.targetDir)) bad("run identity incomplete: run.targetDir is missing");
  const started = nonEmpty(run.startedAt) ? Date.parse(run.startedAt) : NaN;
  const ended = nonEmpty(run.endedAt) ? Date.parse(run.endedAt) : NaN;
  if (Number.isNaN(started)) bad("run identity incomplete: run.startedAt is missing or unparseable");
  if (Number.isNaN(ended)) bad("run identity incomplete: run.endedAt is missing or unparseable");
  if (!Number.isNaN(started) && !Number.isNaN(ended) && ended < started) {
    bad(`run identity inconsistent: run.endedAt (${run.endedAt}) is before run.startedAt (${run.startedAt})`);
  }
  const tool = run.tool;
  if (!tool || typeof tool !== "object" || Array.isArray(tool)) {
    bad("run identity incomplete: run.tool is missing");
  } else {
    if (!nonEmpty(tool.git)) bad("run identity incomplete: run.tool.git is missing");
    if (!nonEmpty(tool.node)) bad("run identity incomplete: run.tool.node is missing");
  }
  return problems;
}

// TASK-727: per-check measurement entries (the single metric shape
// shared by receipt producers, the budget measurement path and the
// aggregator below):
//   { check, status: "PASS"|"FAIL"|"NOT_RUN",
//     durationS: number>=0 (required for PASS/FAIL; null for NOT_RUN),
//     memoryMaxRssKb: number>0 | null (null = not observable here),
//     profile?: string (falls back to run.profile when aggregating),
//     coldWarm?: "cold"|"warm"|null (null = not applicable),
//     environment?: { platform?, arch?, node?, load1?, ... } }
export const CHECK_METRIC_STATUSES = ["PASS", "FAIL", "NOT_RUN"];

export function checkMetricsProblems(receipt) {
  const problems = [];
  if (!receipt || typeof receipt !== "object" || Array.isArray(receipt)) return problems;
  const metrics = receipt.checkMetrics;
  if (metrics === undefined) return problems;
  const bad = (message) => problems.push({ code: "checkMetrics", message });
  if (!Array.isArray(metrics)) {
    bad("checkMetrics is present but not an array");
    return problems;
  }
  const checks = Array.isArray(receipt.checks) ? receipt.checks : [];
  const notRun = Array.isArray(receipt.notRun) ? receipt.notRun : [];
  const nonEmpty = (v) => typeof v === "string" && v.length > 0;
  const seen = new Set();
  metrics.forEach((entry, i) => {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      bad(`checkMetrics[${i}] is not an object`);
      return;
    }
    const label = nonEmpty(entry.check) ? entry.check : `checkMetrics[${i}]`;
    if (!nonEmpty(entry.check)) {
      bad(`checkMetrics[${i}]: check name is missing`);
    } else if (seen.has(entry.check)) {
      bad(`checkMetrics[${i}]: duplicate metric for check "${entry.check}" in one receipt`);
    } else {
      seen.add(entry.check);
    }
    if (!CHECK_METRIC_STATUSES.includes(entry.status)) {
      bad(`${label}: status ${String(entry.status)} is not one of ${CHECK_METRIC_STATUSES.join("/")}`);
    }
    if (entry.durationS === undefined) {
      bad(`${label}: durationS is required (number when the check ran, null only for NOT_RUN)`);
    } else if (entry.durationS !== null && !(typeof entry.durationS === "number" && Number.isFinite(entry.durationS) && entry.durationS >= 0)) {
      bad(`${label}: durationS ${String(entry.durationS)} is not a finite number >= 0`);
    } else if (entry.status === "NOT_RUN" && entry.durationS !== null) {
      bad(`${label}: NOT_RUN entries carry durationS null (the check did not run; a measured time would fabricate execution)`);
    } else if ((entry.status === "PASS" || entry.status === "FAIL") && entry.durationS === null) {
      bad(`${label}: ${entry.status} entries carry a measured durationS number (null is reserved for NOT_RUN)`);
    }
    if (entry.memoryMaxRssKb === undefined) {
      bad(`${label}: memoryMaxRssKb is required (number when observable, null when not)`);
    } else if (entry.memoryMaxRssKb !== null && !(typeof entry.memoryMaxRssKb === "number" && Number.isFinite(entry.memoryMaxRssKb) && entry.memoryMaxRssKb > 0)) {
      bad(`${label}: memoryMaxRssKb ${String(entry.memoryMaxRssKb)} is not a finite number > 0 (use null when memory is not observable)`);
    }
    if (entry.coldWarm !== undefined && entry.coldWarm !== null && entry.coldWarm !== "cold" && entry.coldWarm !== "warm") {
      bad(`${label}: coldWarm ${String(entry.coldWarm)} is not "cold", "warm" or null`);
    }
    if (entry.profile !== undefined && !nonEmpty(entry.profile)) {
      bad(`${label}: profile, when present, must be a non-empty string`);
    }
    if (entry.environment !== undefined && (!entry.environment || typeof entry.environment !== "object" || Array.isArray(entry.environment))) {
      bad(`${label}: environment, when present, must be an object`);
    }
    if (entry.status === "PASS" && Array.isArray(receipt.checks) && !checks.includes(entry.check)) {
      bad(`${label}: PASS metric but the check is absent from checks[] (a failed or never-run check never accredits, timed or not)`);
    }
    if (entry.status === "FAIL" && checks.includes(entry.check)) {
      bad(`${label}: FAIL metric but the check is listed in checks[] (passed checks only)`);
    }
    if (entry.status === "NOT_RUN" && !notRun.some((e) => e && typeof e === "object" && e.check === entry.check)) {
      bad(`${label}: NOT_RUN metric without a matching notRun[] entry`);
    }
  });
  return problems;
}

export function receiptProblems(receipt, { head = null, treeKey = null, source = null, requiredChecks = [], runId = null } = {}) {
  if (!receipt || typeof receipt !== "object" || Array.isArray(receipt)) {
    return [{ code: "not-object", message: "receipt is not a JSON object" }];
  }
  const problems = [];
  if (head !== null && head !== undefined && receipt.head !== head) {
    problems.push({
      code: "head",
      message: `head mismatch (receipt ${String(receipt.head).slice(0, 12)} != expected ${String(head).slice(0, 12)})`,
    });
  }
  if (treeKey !== null && treeKey !== undefined && receipt.treeKey !== treeKey) {
    problems.push({
      code: "treeKey",
      message: `treeKey mismatch (receipt ${String(receipt.treeKey).slice(0, 12)} != expected ${String(treeKey).slice(0, 12)})`,
    });
  }
  if (source !== null && source !== undefined && receipt.source !== source) {
    problems.push({
      code: "source",
      message: `source mismatch (receipt ${String(receipt.source)} != expected ${source})`,
    });
  }
  problems.push(...runIdentityProblems(receipt, { runId }));
  problems.push(...checkMetricsProblems(receipt));
  if (requiredChecks.length > 0) {
    const checks = Array.isArray(receipt.checks) ? receipt.checks : [];
    for (const required of requiredChecks) {
      if (!checks.includes(required)) {
        problems.push({
          code: "checks",
          message: `checks[] lacks required check "${required}"`,
        });
      }
    }
  }
  return problems;
}

export function isValidReceipt(receipt, expected) {
  return receiptProblems(receipt, expected).length === 0;
}

// Read + parse without throwing. Returns { receipt, problem } where
// problem is null on success or { code, message } with code one of
// "missing" | "unreadable" | "unparseable".
export function readReceipt(receiptPath) {
  let raw;
  try {
    raw = readFileSync(receiptPath, "utf8");
  } catch (e) {
    const code = e && e.code === "ENOENT" ? "missing" : "unreadable";
    return { receipt: null, problem: { code, message: `cannot read ${receiptPath}: ${e.message}` } };
  }
  try {
    return { receipt: JSON.parse(raw), problem: null };
  } catch (e) {
    return { receipt: null, problem: { code: "unparseable", message: `cannot parse ${receiptPath}: ${e.message}` } };
  }
}

// Full check of a receipt file against an expectation: read errors and
// contract problems are returned together, never thrown.
export function receiptFileProblems(receiptPath, expected) {
  const { receipt, problem } = readReceipt(receiptPath);
  if (problem) return { receipt: null, problems: [problem] };
  return { receipt, problems: receiptProblems(receipt, expected) };
}

// TASK-717: superset accreditation. A receipt check may accredit a
// required check only when ALL of these hold:
//   - the receipt is valid under the shared contract above (same
//     HEAD + treeKey, expected source, complete TASK-694 run identity,
//     and every accrediting check present in checks[] — receipts are
//     minted only on green, so an absent check means failed or never
//     run; a check also listed in notRun[] is refused explicitly:
//     a failure/NOT_RUN is never reused),
//   - the union of the accrediting checks' test segments (registry
//     below) covers every segment the required check needs (the test
//     list is satisfied — a subset never accredits its superset),
//   - target/profile/features match: every registry entry pins the
//     cargo profile and feature set its pipeline stage actually runs
//     (dev + default features for the checks below; the full gate's
//     --release workspace run mints no receipt and is therefore never
//     interchangeable with dev evidence), and when a targetDir is
//     supplied the receipt run's targetDir must equal it.
// The registry mirrors the versioned pipeline definitions (the
// pipelines are part of the treeKey, so a command change invalidates
// old receipts); receipts.test.mjs pins registry and pipeline text
// together so the two cannot drift apart silently.
export const CHECK_COVERAGE = {
  "editor-model-lib": {
    segments: ["editor-model:lib"],
    cargoProfile: "dev",
    features: "default",
  },
  "editor-model-tests": {
    segments: ["editor-model:lib", "editor-model:tests", "editor-model:doc"],
    cargoProfile: "dev",
    features: "default",
  },
  "editor-application-tests": {
    segments: [
      "editor-application:lib",
      "editor-application:tests",
      "editor-application:doc",
      "editor-application:gallery_corpus",
    ],
    cargoProfile: "dev",
    features: "default",
  },
  "gallery-corpus": {
    segments: ["editor-application:gallery_corpus"],
    cargoProfile: "dev",
    features: "default",
  },
};

export function coverageProblems(
  receipt,
  expected,
  { requiredCheck, viaChecks = [], registry = CHECK_COVERAGE, targetDir = null } = {},
) {
  const problems = [];
  const bad = (message) => problems.push({ code: "coverage", message });
  const required = registry[requiredCheck];
  if (!required) {
    bad(`no coverage registry entry for required check "${requiredCheck}"; superset accreditation refuses unknown checks`);
  }
  problems.push(...receiptProblems(receipt, { ...expected, requiredChecks: viaChecks }));
  const notRun = receipt && typeof receipt === "object" && Array.isArray(receipt.notRun) ? receipt.notRun : [];
  for (const via of viaChecks) {
    if (notRun.some((e) => e && typeof e === "object" && e.check === via)) {
      bad(`check "${via}" is recorded in notRun[] (status ${String(notRun.find((e) => e && e.check === via).status)}); a failed or NOT_RUN check is never reused as accreditation`);
    }
  }
  if (targetDir !== null && targetDir !== undefined) {
    const runTargetDir = receipt && typeof receipt === "object" ? receipt.run?.targetDir : undefined;
    if (runTargetDir !== targetDir) {
      bad(`targetDir mismatch (receipt ${String(runTargetDir)} != expected ${targetDir}); evidence from another target dir never accredits`);
    }
  }
  if (!required) return problems;
  const covered = new Set();
  for (const via of viaChecks) {
    const cov = registry[via];
    if (!cov) {
      bad(`no coverage registry entry for accrediting check "${via}"; superset accreditation refuses unknown checks`);
      continue;
    }
    if (cov.cargoProfile !== required.cargoProfile) {
      bad(`cargo profile mismatch: "${via}" ran cargo profile ${cov.cargoProfile} but "${requiredCheck}" requires ${required.cargoProfile}; dev/release evidence is never interchangeable`);
    }
    if (cov.features !== required.features) {
      bad(`features mismatch: "${via}" ran features ${cov.features} but "${requiredCheck}" requires ${required.features}`);
    }
    for (const segment of cov.segments) covered.add(segment);
  }
  for (const segment of required.segments) {
    if (!covered.has(segment)) {
      bad(`accrediting checks [${viaChecks.join(", ")}] do not cover segment "${segment}" required by "${requiredCheck}"; the required test list is not satisfied (a subset never accredits its superset)`);
    }
  }
  return problems;
}

// TASK-727: the single aggregator for per-check measurements. Every
// consumer (budget baseline samples, receipt analysis, pyramid
// records) aggregates through here so median/p95/memory semantics
// cannot drift between tools. Grouping is the equivalence boundary
// for statistics: same check, same profile (entry profile, else the
// receipt run profile), same coldWarm variant, same platform/arch.
// The semantic test-list equivalence of a check stays CHECK_COVERAGE
// (segments/cargoProfile/features are carried onto each group when
// the registry knows the check); samples from other profiles or
// variants never pool. Duration/memory statistics cover PASS samples
// only — FAIL and NOT_RUN samples are counted in `statuses` (never
// hidden) but never pollute a steady-state distribution. A group
// with no PASS duration reports duration null (count 0 shown via
// statuses), never a fabricated zero. p95 is nearest-rank
// (sorted index ceil(0.95*n)-1); median is the middle value, or the
// mean of the two middles for even counts. Invalid entries (the
// validator's job to reject a receipt) are skipped here so the
// aggregator itself stays total and never throws.
const round3 = (v) => Math.round(v * 1000) / 1000;

export function summarizeDurations(values) {
  const xs = (Array.isArray(values) ? values : [])
    .filter((v) => typeof v === "number" && Number.isFinite(v) && v >= 0)
    .sort((a, b) => a - b);
  if (xs.length === 0) return null;
  const mid = Math.floor(xs.length / 2);
  const medianS = xs.length % 2 === 1 ? xs[mid] : (xs[mid - 1] + xs[mid]) / 2;
  const p95S = xs[Math.max(0, Math.ceil(0.95 * xs.length) - 1)];
  return {
    count: xs.length,
    minS: round3(xs[0]),
    medianS: round3(medianS),
    p95S: round3(p95S),
    maxS: round3(xs[xs.length - 1]),
  };
}

export function aggregateCheckMetrics(receipts = []) {
  const groups = new Map();
  for (const receipt of Array.isArray(receipts) ? receipts : []) {
    if (!receipt || typeof receipt !== "object" || Array.isArray(receipt)) continue;
    const metrics = Array.isArray(receipt.checkMetrics) ? receipt.checkMetrics : [];
    const runProfile = receipt.run && typeof receipt.run === "object" && typeof receipt.run.profile === "string" && receipt.run.profile.length > 0
      ? receipt.run.profile
      : null;
    const seen = new Set();
    for (const entry of metrics) {
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) continue;
      if (typeof entry.check !== "string" || entry.check.length === 0) continue;
      if (seen.has(entry.check)) continue;
      seen.add(entry.check);
      if (!CHECK_METRIC_STATUSES.includes(entry.status)) continue;
      const profile = typeof entry.profile === "string" && entry.profile.length > 0 ? entry.profile : runProfile;
      const coldWarm = entry.coldWarm === "cold" || entry.coldWarm === "warm" ? entry.coldWarm : null;
      const env = entry.environment && typeof entry.environment === "object" && !Array.isArray(entry.environment) ? entry.environment : {};
      const platform = typeof env.platform === "string" ? env.platform : null;
      const arch = typeof env.arch === "string" ? env.arch : null;
      const key = [entry.check, profile ?? "", coldWarm ?? "", platform ?? "", arch ?? ""].join("|");
      let group = groups.get(key);
      if (!group) {
        const cov = CHECK_COVERAGE[entry.check] ?? null;
        group = {
          check: entry.check,
          profile,
          coldWarm,
          environment: { platform, arch },
          segments: cov ? [...cov.segments] : null,
          cargoProfile: cov ? cov.cargoProfile : null,
          features: cov ? cov.features : null,
          samples: 0,
          statuses: { PASS: 0, FAIL: 0, NOT_RUN: 0 },
          passDurationsS: [],
          passMemoryKb: [],
        };
        groups.set(key, group);
      }
      group.samples += 1;
      group.statuses[entry.status] += 1;
      if (entry.status === "PASS") {
        if (typeof entry.durationS === "number" && Number.isFinite(entry.durationS) && entry.durationS >= 0) {
          group.passDurationsS.push(entry.durationS);
        }
        if (typeof entry.memoryMaxRssKb === "number" && Number.isFinite(entry.memoryMaxRssKb) && entry.memoryMaxRssKb > 0) {
          group.passMemoryKb.push(entry.memoryMaxRssKb);
        }
      }
    }
  }
  return [...groups.values()]
    .map(({ passDurationsS, passMemoryKb, ...group }) => ({
      ...group,
      duration: summarizeDurations(passDurationsS),
      memory: passMemoryKb.length > 0
        ? {
            count: passMemoryKb.length,
            maxRssKb: Math.max(...passMemoryKb),
            medianRssKb: Math.round(summarizeDurations(passMemoryKb).medianS),
          }
        : null,
    }))
    .sort((a, b) =>
      [a.check, a.profile ?? "", a.coldWarm ?? "", a.environment.platform ?? "", a.environment.arch ?? ""]
        .join("|")
        .localeCompare(
          [b.check, b.profile ?? "", b.coldWarm ?? "", b.environment.platform ?? "", b.environment.arch ?? ""].join("|"),
        ),
    );
}
