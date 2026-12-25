// TASK-402: generic receipt checker over the shared contract
// (receipt-contract.mjs). Thin CLI wrapper; all rules live there.
// Usage: node tools/pipeline-receipts/check-receipt.mjs <receipt> <head> <treeKey> <source> <requiredChecks-csv>
// Exit 0 = valid (silent); exit 1 = invalid/unreadable, cause on stderr. Never throws.
import { readReceipt, receiptProblems } from "./receipt-contract.mjs";

const [receiptPath, head, treeKey, source, requiredCsv] = process.argv.slice(2);
if (!receiptPath || !head || !treeKey || !source || requiredCsv === undefined) {
  console.error("check-receipt: usage: <receipt> <head> <treeKey> <source> <requiredChecks-csv>");
  process.exit(1);
}
const requiredChecks = requiredCsv === "" ? [] : requiredCsv.split(",").filter(Boolean);
const { receipt, problem } = readReceipt(receiptPath);
if (problem) {
  console.error(`check-receipt: ${problem.message}`);
  process.exit(1);
}
const problems = receiptProblems(receipt, { head, treeKey, source, requiredChecks });
if (problems.length > 0) {
  console.error(`check-receipt: ${receiptPath} invalid: ${problems.map((p) => p.message).join("; ")}`);
  process.exit(1);
}
