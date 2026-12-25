#!/usr/bin/env bash
# TASK-402: single producer for pipeline receipts. Replaces the former
# per-pipeline `printf ... > target/pipeline-receipts/<gate>.json`
# (non-atomic: concurrent readers/writers could observe a truncated
# receipt, and the minted treeKey described the tree at mint time with
# no proof it matched the tree the checks actually ran on).
#
# Usage: record-receipt.sh <dest> <source> <checks-json-array>
#                          <notrun-json-fragment-or-empty> <start-stamp-or-empty>
#
# Guarantees (any failure exits 1, publishes nothing, and leaves a
# pre-existing dest receipt byte-identical):
#   - HEAD and treeKey are computed now (tree-key.sh, fail-closed);
#   - when a start stamp is given it must exist and equal the current
#     treeKey, proving inputs did not change during execution;
#   - the JSON is written to a unique temp file in dest's directory,
#     validated against the shared contract (receipt-contract.mjs:
#     exact head/treeKey/source + checks[]) and fsynced BEFORE publish;
#   - publication is a same-directory rename (atomic): concurrent
#     readers see either the old complete receipt or the new complete
#     receipt, never a truncated one; concurrent minters each publish
#     a complete receipt and the last rename wins whole.
set -o pipefail
dest=${1:-}
source=${2:-}
checks_json=${3:-}
notrun_frag=${4:-}
stamp=${5:-}
if [ -z "$dest" ] || [ -z "$source" ] || [ -z "$checks_json" ]; then
  echo "record-receipt: usage: record-receipt.sh <dest> <source> <checks-json-array> <notrun-fragment-or-empty> <start-stamp-or-empty>" >&2
  exit 1
fi
here=$(cd -- "$(dirname -- "$0")" && pwd) || {
  echo "record-receipt: cannot locate tools/pipeline-receipts directory" >&2
  exit 1
}
fail() {
  echo "record-receipt: $1; receipt NOT recorded ($dest untouched)" >&2
  exit 1
}
[ -d "$dest" ] && fail "destination '$dest' is a directory"
dir=$(dirname -- "$dest")
mkdir -p -- "$dir" || fail "cannot create receipt directory '$dir'"
head=$(git rev-parse HEAD) || fail "cannot read HEAD"
tree=$("$here/tree-key.sh") || fail "cannot compute tree fingerprint"
case "$head" in
  *[!0-9a-f]*|'') fail "malformed HEAD '$head'" ;;
esac
case "$tree" in
  *[!0-9a-f]*|'') fail "malformed tree fingerprint '$tree'" ;;
esac
if [ -n "$stamp" ]; then
  [ -f "$stamp" ] || fail "start stamp '$stamp' missing (pipeline start identity was not captured)"
  start_tree=$(cat -- "$stamp") || fail "cannot read start stamp '$stamp'"
  start_tree=$(printf '%s' "$start_tree" | tr -d '[:space:]')
  [ "$start_tree" = "$tree" ] || fail "tree changed during execution (start ${start_tree:-<empty>} != mint $tree)"
fi
tmp=$(mktemp -- "$dir/.record-receipt.XXXXXX") || fail "cannot create temp receipt in '$dir'"
trap 'rm -f -- "$tmp"' EXIT
printf '{"head":"%s","treeKey":"%s","checks":%s%s,"source":"%s"}\n' "$head" "$tree" "$checks_json" "$notrun_frag" "$source" > "$tmp" \
  || fail "cannot write temp receipt"
chmod 0644 -- "$tmp" || fail "cannot chmod temp receipt"
RECEIPT_TMP="$tmp" RECEIPT_HEAD="$head" RECEIPT_TREE="$tree" RECEIPT_SOURCE="$source" RECEIPT_CHECKS_JSON="$checks_json" \
  RECEIPT_CONTRACT="$here/receipt-contract.mjs" node --input-type=module -e '
    import { openSync, fsyncSync, closeSync } from "node:fs";
    import { pathToFileURL } from "node:url";
    const { receiptFileProblems } = await import(pathToFileURL(process.env.RECEIPT_CONTRACT).href);
    const tmp = process.env.RECEIPT_TMP;
    let required;
    try {
      required = JSON.parse(process.env.RECEIPT_CHECKS_JSON);
    } catch (e) {
      console.error(`record-receipt: checks argument is not valid JSON: ${e.message}`);
      process.exit(1);
    }
    if (!Array.isArray(required)) {
      console.error("record-receipt: checks argument is not a JSON array");
      process.exit(1);
    }
    const { problems } = receiptFileProblems(tmp, {
      head: process.env.RECEIPT_HEAD,
      treeKey: process.env.RECEIPT_TREE,
      source: process.env.RECEIPT_SOURCE,
      requiredChecks: required,
    });
    if (problems.length > 0) {
      console.error(`record-receipt: temp receipt failed self-validation: ${problems.map((p) => p.message).join("; ")}`);
      process.exit(1);
    }
    const fd = openSync(tmp, "r");
    try { fsyncSync(fd); } finally { closeSync(fd); }
  ' || fail "temp receipt failed validation"
mv -- "$tmp" "$dest" || fail "cannot publish receipt (rename failed)"
trap - EXIT
echo "RECEIPT recorded: $dest head=$head tree=$tree"
