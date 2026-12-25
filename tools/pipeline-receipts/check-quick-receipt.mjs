// TASK-396/402: validate a quick-gate receipt. CLI kept stable for the
// contracts pipelines; the rules are the shared contract in
// receipt-contract.mjs (no reimplementation here).
// Usage: node tools/pipeline-receipts/check-quick-receipt.mjs <receipt> <head> <treeKey> <requiredCheck>
// Exit 0 = valid (silent); exit 1 = invalid, cause on stderr. Never throws.
import { readReceipt, receiptProblems } from "./receipt-contract.mjs";

const [receiptPath, head, treeKey, requiredCheck] = process.argv.slice(2);
if (!receiptPath || !head || !treeKey || !requiredCheck) {
  console.error("check-quick-receipt: usage: <receipt> <head> <treeKey> <requiredCheck>");
  process.exit(1);
}
const { receipt, problem } = readReceipt(receiptPath);
if (problem) {
  console.error(`check-quick-receipt: ${problem.message}`);
  process.exit(1);
}
const problems = receiptProblems(receipt, {
  head,
  treeKey,
  source: "pipelines/ci/quick.pipeline.kts",
  requiredChecks: [requiredCheck],
});
if (problems.length > 0) {
  console.error(`check-quick-receipt: ${receiptPath} invalid: ${problems.map((p) => p.message).join("; ")}`);
  process.exit(1);
}
