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
//   - receipt.checks[] contains every required check.
// Validation never throws and never passes on capture errors: missing,
// unreadable or unparseable files yield problems, not a PASS.
import { readFileSync } from "node:fs";

export function receiptProblems(receipt, { head = null, treeKey = null, source = null, requiredChecks = [] } = {}) {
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
