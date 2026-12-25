// TASK-396: validate a quick-gate receipt as parsed JSON (TASK-390):
// exact head/treeKey/source equality plus a required checks[] entry.
// Usage: node tools/pipeline-receipts/check-quick-receipt.mjs <receipt> <head> <treeKey> <requiredCheck>
// Exit 0 = valid (silent); exit 1 = invalid, cause on stderr. Never throws.
import { readFileSync } from "node:fs";

const [receiptPath, head, treeKey, requiredCheck] = process.argv.slice(2);
if (!receiptPath || !head || !treeKey || !requiredCheck) {
  console.error("check-quick-receipt: usage: <receipt> <head> <treeKey> <requiredCheck>");
  process.exit(1);
}
let r;
try {
  r = JSON.parse(readFileSync(receiptPath, "utf8"));
} catch (e) {
  console.error(`check-quick-receipt: cannot read/parse ${receiptPath}: ${e.message}`);
  process.exit(1);
}
const fail = (why) => {
  console.error(`check-quick-receipt: ${receiptPath} invalid: ${why}`);
  process.exit(1);
};
if (!r || typeof r !== "object") fail("receipt is not a JSON object");
if (r.head !== head) fail(`head mismatch (receipt ${r.head} != current ${head})`);
if (r.treeKey !== treeKey) fail(`treeKey mismatch (receipt ${String(r.treeKey).slice(0, 12)} != current ${treeKey.slice(0, 12)})`);
if (r.source !== "pipelines/ci/quick.pipeline.kts") fail(`source mismatch (receipt ${r.source})`);
if (!Array.isArray(r.checks) || !r.checks.includes(requiredCheck)) fail(`checks[] lacks required "${requiredCheck}"`);
