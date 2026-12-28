#!/usr/bin/env bash
# TASK-402: single producer for pipeline receipts. Replaces the former
# per-pipeline `printf ... > target/pipeline-receipts/<gate>.json`
# (non-atomic: concurrent readers/writers could observe a truncated
# receipt, and the minted treeKey described the tree at mint time with
# no proof it matched the tree the checks actually ran on).
#
# Usage: record-receipt.sh <dest> <source> <checks-json-array>
#                          <notrun-json-fragment-or-empty> <start-stamp>
#                          [profile] [check-metrics-json-fragment-or-empty]
# TASK-727: the optional metrics fragment mirrors the notRun fragment
# shape (leading comma, e.g. ',"checkMetrics":[{...}]'); the assembled
# receipt is self-validated against receipt-contract.mjs including
# checkMetricsProblems before publish, so an incoherent metric refuses
# the mint exactly like a malformed checks array.
#
# Guarantees (any failure exits 1, publishes nothing, and leaves a
# pre-existing dest receipt byte-identical):
#   - HEAD and treeKey are computed now (tree-key.sh, fail-closed);
#   - TASK-694: the start stamp is REQUIRED and must be a
#     pipeline-run-stamp/v1 JSON whose run still owns its <stamp>.claim,
#     whose headStart/treeKeyStart equal the current HEAD/treeKey
#     (both extremes checked: a mid-run commit or edit — including a
#     move to another clean commit — refuses the mint), and whose
#     source/profile match this mint (profile arg, when given);
#   - the receipt carries the full run identity (runId, head/tree at
#     both extremes, startedAt/endedAt, source, profile, targetDir,
#     tool identity) copied from the stamp, and is validated against
#     the shared contract (receipt-contract.mjs) before publish;
#   - the JSON is written to a unique temp file in dest's directory,
#     fsynced BEFORE publish;
#   - publication is a same-directory rename (atomic): concurrent
#     readers see either the old complete receipt or the new complete
#     receipt, never a truncated one; concurrent minters each publish
#     a complete receipt and the last rename wins whole;
#   - TASK-694: a successful publish consumes stamp+claim (only while
#     the claim still carries this stamp's runId), so the same stamp
#     cannot mint twice and a finished run frees its stamp path.
set -o pipefail
dest=${1:-}
source=${2:-}
checks_json=${3:-}
notrun_frag=${4:-}
stamp=${5:-}
profile=${6:-}
metrics_frag=${7:-}
if [ -z "$dest" ] || [ -z "$source" ] || [ -z "$checks_json" ] || [ -z "$stamp" ]; then
  echo "record-receipt: usage: record-receipt.sh <dest> <source> <checks-json-array> <notrun-fragment-or-empty> <start-stamp> [profile] [check-metrics-fragment-or-empty]" >&2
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
[ -f "$stamp" ] || fail "start stamp '$stamp' missing (pipeline start identity was not captured)"
tmp=$(mktemp -- "$dir/.record-receipt.XXXXXX") || fail "cannot create temp receipt in '$dir'"
trap 'rm -f -- "$tmp"' EXIT
chmod 0644 -- "$tmp" || fail "cannot chmod temp receipt"
# The node block owns stamp parsing, claim/profile/source/extreme
# verification, receipt assembly (incl. the TASK-694 run identity),
# contract self-validation and fsync. It prints RUNID:<id> on success
# so the shell can consume exactly its own stamp+claim after publish.
mint_out=$(
RECEIPT_TMP="$tmp" RECEIPT_HEAD="$head" RECEIPT_TREE="$tree" RECEIPT_SOURCE="$source" \
RECEIPT_CHECKS_JSON="$checks_json" RECEIPT_NOTRUN_FRAG="$notrun_frag" \
RECEIPT_STAMP="$stamp" RECEIPT_PROFILE="$profile" \
RECEIPT_METRICS_FRAG="$metrics_frag" \
RECEIPT_CONTRACT="$here/receipt-contract.mjs" node --input-type=module -e '
    import { openSync, fsyncSync, closeSync, readFileSync, writeFileSync } from "node:fs";
    import { pathToFileURL } from "node:url";
    const { receiptFileProblems } = await import(pathToFileURL(process.env.RECEIPT_CONTRACT).href);
    const fail = (msg) => { console.error(`record-receipt: ${msg}`); process.exit(1); };
    const tmp = process.env.RECEIPT_TMP;
    let stamp;
    try {
      stamp = JSON.parse(readFileSync(process.env.RECEIPT_STAMP, "utf8"));
    } catch (e) {
      fail(`start stamp ${process.env.RECEIPT_STAMP} is not a pipeline-run-stamp/v1 JSON (TASK-694 identity required; re-capture at gate start): ${e.message}`);
    }
    if (!stamp || typeof stamp !== "object" || stamp.format !== "pipeline-run-stamp/v1") {
      fail(`start stamp ${process.env.RECEIPT_STAMP} is not a pipeline-run-stamp/v1 JSON (TASK-694 identity required; re-capture at gate start)`);
    }
    const claimPath = `${process.env.RECEIPT_STAMP}.claim`;
    let claimRunId = "";
    try {
      claimRunId = readFileSync(claimPath, "utf8").trim().split(/\s+/)[0] ?? "";
    } catch (e) {
      fail(`start stamp claim ${claimPath} missing or unreadable (run ownership cannot be proven; another run may own this stamp): ${e.message}`);
    }
    if (claimRunId !== stamp.runId) {
      fail(`start stamp claim mismatch (stamp run ${String(stamp.runId)} != claim run ${claimRunId}); a concurrent run owns this stamp path`);
    }
    if (stamp.headStart !== process.env.RECEIPT_HEAD) {
      fail(`HEAD changed during execution (start ${String(stamp.headStart).slice(0, 12)} != mint ${process.env.RECEIPT_HEAD.slice(0, 12)}); checks ran on the previous HEAD and cannot be attributed to the current one`);
    }
    if (stamp.treeKeyStart !== process.env.RECEIPT_TREE) {
      fail(`tree changed during execution (start ${String(stamp.treeKeyStart).slice(0, 12)} != mint ${process.env.RECEIPT_TREE.slice(0, 12)})`);
    }
    if (stamp.source && stamp.source !== process.env.RECEIPT_SOURCE) {
      fail(`evidence origin mismatch (stamp source ${stamp.source} != mint source ${process.env.RECEIPT_SOURCE})`);
    }
    const profile = process.env.RECEIPT_PROFILE || stamp.profile || "default";
    if (process.env.RECEIPT_PROFILE && stamp.profile && stamp.profile !== profile) {
      fail(`profile mismatch (stamp profile ${stamp.profile} != mint profile ${profile})`);
    }
    let required;
    try {
      required = JSON.parse(process.env.RECEIPT_CHECKS_JSON);
    } catch (e) {
      fail(`checks argument is not valid JSON: ${e.message}`);
    }
    if (!Array.isArray(required)) fail("checks argument is not a JSON array");
    const receipt = {
      head: process.env.RECEIPT_HEAD,
      treeKey: process.env.RECEIPT_TREE,
      checks: required,
      source: process.env.RECEIPT_SOURCE,
      run: {
        runId: stamp.runId,
        source: process.env.RECEIPT_SOURCE,
        profile,
        headStart: stamp.headStart,
        headEnd: process.env.RECEIPT_HEAD,
        treeKeyStart: stamp.treeKeyStart,
        treeKeyEnd: process.env.RECEIPT_TREE,
        startedAt: stamp.startedAt,
        endedAt: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
        targetDir: stamp.targetDir,
        tool: stamp.tool,
      },
    };
    const notrunFrag = process.env.RECEIPT_NOTRUN_FRAG;
    if (notrunFrag) {
      let extra;
      try {
        extra = JSON.parse(`{"_notrun_fragment":1${notrunFrag}}`);
      } catch (e) {
        fail(`notRun fragment is not valid JSON: ${e.message}`);
      }
      // TASK-727: read the own key of the fragment (the sentinel key holds
      // the literal 1; assigning it minted notRun:1 and silently lost
      // the NOT_RUN evidence on every freshly minted contracts receipt).
      receipt.notRun = extra.notRun;
    }
    const metricsFrag = process.env.RECEIPT_METRICS_FRAG;
    if (metricsFrag) {
      let extra;
      try {
        extra = JSON.parse(`{"_metrics_fragment":1${metricsFrag}}`);
      } catch (e) {
        fail(`check-metrics fragment is not valid JSON: ${e.message}`);
      }
      receipt.checkMetrics = extra.checkMetrics;
    }
    writeFileSync(tmp, JSON.stringify(receipt) + "\n");
    const { problems } = receiptFileProblems(tmp, {
      head: process.env.RECEIPT_HEAD,
      treeKey: process.env.RECEIPT_TREE,
      source: process.env.RECEIPT_SOURCE,
      requiredChecks: required,
      runId: stamp.runId,
    });
    if (problems.length > 0) {
      fail(`temp receipt failed self-validation: ${problems.map((p) => p.message).join("; ")}`);
    }
    const fd = openSync(tmp, "r");
    try { fsyncSync(fd); } finally { closeSync(fd); }
    console.log(`RUNID:${stamp.runId}`);
  ' 2>&1) || fail "stamp/receipt validation failed: $mint_out"
run_id=$(printf '%s\n' "$mint_out" | sed -n 's/^RUNID://p' | head -n 1)
[ -n "$run_id" ] || fail "internal error: minting run identity not returned"
mv -- "$tmp" "$dest" || fail "cannot publish receipt (rename failed)"
trap - EXIT
# Consume stamp+claim, only while the claim still carries this runId.
claim_run=$(awk 'NR==1 {print $1}' "$stamp.claim" 2>/dev/null)
if [ "$claim_run" = "$run_id" ]; then
  rm -f -- "$stamp" "$stamp.claim" || echo "record-receipt: WARNING: published receipt but could not consume stamp '$stamp' (+claim); remove them before reusing this stamp path" >&2
fi
echo "RECEIPT recorded: $dest head=$head tree=$tree runId=$run_id"
