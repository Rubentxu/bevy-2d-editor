#!/usr/bin/env bash
# TASK-402: capture the working-tree fingerprint at pipeline start into
# a stamp file, so record-receipt.sh can prove at mint time that the
# inputs did not change while the gate ran. A receipt minted at the end
# with the then-current treeKey would otherwise claim checks passed on
# a tree different from the one actually tested (mid-run edits).
# TASK-694: the stamp is now a per-run JSON identity, not a bare
# treeKey line on a fixed path: runId, HEAD inicial (headStart),
# treeKeyStart, evidencia de origen (source), profile, targetDir and
# tool identity (git/node versions + sha256 of tree-key.sh and of this
# script). Capture also claims the stamp slot atomically (hardlink on
# <stamp>.claim): a second simultaneous run on the same stamp path is
# REFUSED and leaves the first run's stamp untouched, instead of
# silently overwriting it; a claim older than RECEIPT_STAMP_TTL_S
# (default 7200) may be taken over, and record-receipt.sh refuses to
# mint if the claim no longer belongs to the stamp's run. A successful
# mint consumes stamp+claim; a crashed run blocks its stamp path until
# the TTL expires or the claim is removed by hand.
# Usage: capture-start-tree.sh <stamp-file> [source] [profile]
# Atomic: writes a temp file in the stamp's directory and renames it
# over the stamp. On any failure exits 1 and leaves the previous stamp
# (or its absence) untouched: callers decide red vs degraded full run.
set -o pipefail
stamp=${1:-}
source=${2:-${RECEIPT_SOURCE:-}}
profile=${3:-${RECEIPT_PROFILE:-default}}
if [ -z "$stamp" ]; then
  echo "capture-start-tree: usage: capture-start-tree.sh <stamp-file> [source] [profile]" >&2
  exit 1
fi
dir=$(dirname -- "$stamp")
mkdir -p -- "$dir" || {
  echo "capture-start-tree: cannot create stamp directory '$dir'" >&2
  exit 1
}
here=$(cd -- "$(dirname -- "$0")" && pwd) || {
  echo "capture-start-tree: cannot locate tools/pipeline-receipts directory" >&2
  exit 1
}
tree=$("$here/tree-key.sh") || {
  echo "capture-start-tree: tree fingerprint NOT captured; stamp '$stamp' untouched" >&2
  exit 1
}
case "$tree" in
  *[!0-9a-f]*|'')
    echo "capture-start-tree: malformed tree fingerprint '$tree'; stamp '$stamp' untouched" >&2
    exit 1
    ;;
esac
head=$(git rev-parse HEAD) || {
  echo "capture-start-tree: cannot read HEAD; stamp '$stamp' untouched" >&2
  exit 1
}
case "$head" in
  *[!0-9a-f]*|'')
    echo "capture-start-tree: malformed HEAD '$head'; stamp '$stamp' untouched" >&2
    exit 1
    ;;
esac
ttl=${RECEIPT_STAMP_TTL_S:-7200}
case "$ttl" in
  *[!0-9]*|'') ttl=7200 ;;
esac
now=$(date +%s) || {
  echo "capture-start-tree: cannot read clock; stamp '$stamp' untouched" >&2
  exit 1
}
rand=$(od -An -N8 -tx1 /dev/urandom 2>/dev/null | tr -d ' \n')
[ -n "$rand" ] || rand="$RANDOM$RANDOM$RANDOM"
run_id="run-$now-$$-$rand"
started_at=$(date -u +%Y-%m-%dT%H:%M:%SZ) || {
  echo "capture-start-tree: cannot format start time; stamp '$stamp' untouched" >&2
  exit 1
}
git_version=$(git --version 2>/dev/null | head -n 1)
[ -n "$git_version" ] || git_version="unavailable"
node_version=$(node --version 2>/dev/null | head -n 1)
[ -n "$node_version" ] || node_version="unavailable"
tree_key_sha=$(sha256sum -- "$here/tree-key.sh" | cut -d' ' -f1) || {
  echo "capture-start-tree: cannot hash tree-key.sh; stamp '$stamp' untouched" >&2
  exit 1
}
self_sha=$(sha256sum -- "$here/capture-start-tree.sh" | cut -d' ' -f1) || {
  echo "capture-start-tree: cannot hash capture-start-tree.sh; stamp '$stamp' untouched" >&2
  exit 1
}
target_dir=${CARGO_TARGET_DIR:-$PWD/target}
case "$target_dir" in
  /*) ;;
  *) target_dir="$PWD/$target_dir" ;;
esac
claim="$stamp.claim"
tmp=$(mktemp -- "$dir/.capture-start-tree.XXXXXX") || {
  echo "capture-start-tree: cannot create temp stamp in '$dir'" >&2
  exit 1
}
claim_tmp=$(mktemp -- "$dir/.capture-start-tree-claim.XXXXXX") || {
  rm -f -- "$tmp"
  echo "capture-start-tree: cannot create temp claim in '$dir'" >&2
  exit 1
}
trap 'rm -f -- "$tmp" "$claim_tmp"' EXIT
STAMP_TMP="$tmp" STAMP_RUN_ID="$run_id" STAMP_SOURCE="$source" STAMP_PROFILE="$profile" \
STAMP_HEAD="$head" STAMP_TREE="$tree" STAMP_STARTED_AT="$started_at" STAMP_STARTED_EPOCH="$now" \
STAMP_GIT_VERSION="$git_version" STAMP_NODE_VERSION="$node_version" \
STAMP_TREE_KEY_SHA="$tree_key_sha" STAMP_SELF_SHA="$self_sha" STAMP_TARGET_DIR="$target_dir" \
  node --input-type=module -e '
    import { writeFileSync } from "node:fs";
    const e = process.env;
    const stamp = {
      format: "pipeline-run-stamp/v1",
      runId: e.STAMP_RUN_ID,
      source: e.STAMP_SOURCE,
      profile: e.STAMP_PROFILE,
      headStart: e.STAMP_HEAD,
      treeKeyStart: e.STAMP_TREE,
      startedAt: e.STAMP_STARTED_AT,
      startedAtEpoch: Number(e.STAMP_STARTED_EPOCH),
      targetDir: e.STAMP_TARGET_DIR,
      tool: {
        git: e.STAMP_GIT_VERSION,
        node: e.STAMP_NODE_VERSION,
        treeKeySha256: e.STAMP_TREE_KEY_SHA,
        captureStartTreeSha256: e.STAMP_SELF_SHA,
      },
    };
    writeFileSync(e.STAMP_TMP, JSON.stringify(stamp, null, 2) + "\n");
  ' || {
  echo "capture-start-tree: cannot write stamp JSON (node unavailable?); stamp '$stamp' untouched" >&2
  exit 1
}
chmod 0644 -- "$tmp" || {
  echo "capture-start-tree: cannot chmod stamp temp file" >&2
  exit 1
}
printf '%s %s\n' "$run_id" "$now" > "$claim_tmp" || {
  echo "capture-start-tree: cannot write claim temp file" >&2
  exit 1
}
# Claim the stamp slot: fresh claim wins atomically; an existing fresh
# claim means another run owns this stamp path — refuse untouched.
if [ -e "$claim" ]; then
  claim_epoch=$(awk 'NR==1 {print $2}' "$claim" 2>/dev/null)
  case "$claim_epoch" in
    *[!0-9]*|'') claim_epoch=0 ;;
  esac
  if [ "$now" -lt "$claim_epoch" ] || [ $((now - claim_epoch)) -lt "$ttl" ]; then
    echo "capture-start-tree: stamp '$stamp' already claimed by a concurrent run (claim age < ${ttl}s); refusing to overwrite another run's stamp" >&2
    exit 1
  fi
  mv -- "$claim_tmp" "$claim" || {
    echo "capture-start-tree: cannot take over stale claim '$claim'" >&2
    exit 1
  }
else
  ln -- "$claim_tmp" "$claim" 2>/dev/null || {
    echo "capture-start-tree: stamp '$stamp' claimed by a concurrent run between check and claim; refusing to overwrite another run's stamp" >&2
    exit 1
  }
  rm -f -- "$claim_tmp"
fi
chmod 0644 -- "$claim" 2>/dev/null || true
mv -- "$tmp" "$stamp" || {
  echo "capture-start-tree: cannot publish stamp '$stamp'" >&2
  exit 1
}
trap - EXIT
echo "RUN STAMP captured: $stamp runId=$run_id head=$head tree=$tree"
