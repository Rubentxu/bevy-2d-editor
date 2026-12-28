// TASK-717: superset accreditation checker over the shared contract
// (receipt-contract.mjs, coverageProblems). Exit 0 = the receipt's
// accrediting checks cover every segment the required check needs at
// the same HEAD+treeKey, target/profile/features (silent); exit 1 =
// invalid, cause on stderr. A subset, a failed/NOT_RUN check, or a
// profile/target mismatch is never a PASS. Never throws.
// Usage: node tools/pipeline-receipts/check-superset-receipt.mjs <receipt> <head> <treeKey> <source> <requiredCheck> <viaChecks-csv> [targetDir]
import { readReceipt, coverageProblems } from "./receipt-contract.mjs";

const [receiptPath, head, treeKey, source, requiredCheck, viaCsv, targetDir] = process.argv.slice(2);
if (!receiptPath || !head || !treeKey || !source || !requiredCheck || viaCsv === undefined) {
  console.error("check-superset-receipt: usage: <receipt> <head> <treeKey> <source> <requiredCheck> <viaChecks-csv> [targetDir]");
  process.exit(1);
}
const viaChecks = viaCsv === "" ? [] : viaCsv.split(",").filter(Boolean);
const { receipt, problem } = readReceipt(receiptPath);
if (problem) {
  console.error(`check-superset-receipt: ${problem.message}`);
  process.exit(1);
}
const problems = coverageProblems(receipt, { head, treeKey, source }, {
  requiredCheck,
  viaChecks,
  targetDir: targetDir === undefined || targetDir === "" ? null : targetDir,
});
if (problems.length > 0) {
  console.error(`check-superset-receipt: ${receiptPath} cannot accredit "${requiredCheck}" via [${viaChecks.join(", ")}]: ${problems.map((p) => p.message).join("; ")}`);
  process.exit(1);
}
