#!/usr/bin/env bash
# TASK-402: capture the working-tree fingerprint at pipeline start into
# a stamp file, so record-receipt.sh can prove at mint time that the
# inputs did not change while the gate ran. A receipt minted at the end
# with the then-current treeKey would otherwise claim checks passed on
# a tree different from the one actually tested (mid-run edits).
# Usage: capture-start-tree.sh <stamp-file>
# Atomic: writes a temp file in the stamp's directory and renames it
# over the stamp. On any failure exits 1 and leaves the previous stamp
# (or its absence) untouched: callers decide red vs degraded full run.
set -o pipefail
stamp=${1:-}
if [ -z "$stamp" ]; then
  echo "capture-start-tree: usage: capture-start-tree.sh <stamp-file>" >&2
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
tmp=$(mktemp -- "$dir/.capture-start-tree.XXXXXX") || {
  echo "capture-start-tree: cannot create temp stamp in '$dir'" >&2
  exit 1
}
trap 'rm -f -- "$tmp"' EXIT
printf '%s\n' "$tree" > "$tmp" || {
  echo "capture-start-tree: cannot write stamp temp file" >&2
  exit 1
}
chmod 0644 -- "$tmp" || {
  echo "capture-start-tree: cannot chmod stamp temp file" >&2
  exit 1
}
mv -- "$tmp" "$stamp" || {
  echo "capture-start-tree: cannot publish stamp '$stamp'" >&2
  exit 1
}
trap - EXIT
echo "TREEKEY captured: $stamp tree=$tree"
