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
