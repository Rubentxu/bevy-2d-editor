#!/usr/bin/env bash
# TASK-396/402: working-tree fingerprint for pipeline receipts (TASK-296/390).
# TASK-694: the payload now starts with the HEAD sha line, so two different
# clean commits fingerprint differently (an empty `git diff HEAD` alone
# could not distinguish them, letting a stamp/receipt minted on one clean
# commit claim evidence for another). Prints the 64-hex treeKey: sha256
# over "<HEAD>\n" + `git diff HEAD` plus, per untracked file (gitignore
# respected; frontend/target/ build residue excluded), a
# "<sha256(content)> <path>" line. This is the ONLY implementation of the
# fingerprint algorithm: JS consumers (scripts/backlog-close.mjs) invoke
# this script instead of reimplementing it, and receipts.test.mjs proves
# it byte-identical to the former standalone JS algorithm on fixtures.
# Fail-closed (TASK-402): any capture failure (not a git tree, git diff
# failing, an untracked file vanishing or becoming unreadable mid-hash)
# exits 1 with the cause on stderr and prints NOTHING on stdout, so no
# caller can mistake a partial fingerprint for a valid treeKey. Callers
# decide: strict stages abort red, lenient stages fall back to a full run.
# Non-regular entries (nested-repo dirs, FIFOs, broken symlinks) are
# skipped, as before: they carry no file content to fingerprint.
set -o pipefail
git rev-parse --git-dir >/dev/null 2>&1 || {
  echo "tree-key: not inside a git work tree; tree fingerprint NOT computed" >&2
  exit 1
}
payload=$(mktemp) || {
  echo "tree-key: cannot create temporary payload file; fingerprint NOT computed" >&2
  exit 1
}
trap 'rm -f "$payload"' EXIT
head=$(git rev-parse HEAD) || {
  echo "tree-key: cannot read HEAD; fingerprint NOT computed" >&2
  exit 1
}
case "$head" in
  *[!0-9a-f]*|'')
    echo "tree-key: malformed HEAD '$head'; fingerprint NOT computed" >&2
    exit 1
    ;;
esac
{
  printf '%s\n' "$head" || exit 1
  git diff HEAD || exit 1
  git ls-files --others --exclude-standard -z -- ':(exclude)frontend/target' | while IFS= read -r -d '' f; do
    [ -f "$f" ] || continue
    h=$(sha256sum -- "$f" < "$f" | cut -d' ' -f1) || {
      echo "tree-key: cannot hash untracked file '$f' (vanished or unreadable during capture); fingerprint NOT computed" >&2
      exit 1
    }
    case "$h" in
      *[!0-9a-f]*|'')
        echo "tree-key: cannot hash untracked file '$f' (hash capture failed); fingerprint NOT computed" >&2
        exit 1
        ;;
    esac
    printf '%s %s\n' "$h" "$f"
  done || exit 1
} > "$payload" || {
  echo "tree-key: failed to collect fingerprint inputs; fingerprint NOT computed" >&2
  exit 1
}
key=$(sha256sum -- "$payload" | cut -c1-64) || {
  echo "tree-key: failed to hash fingerprint payload; fingerprint NOT computed" >&2
  exit 1
}
case "$key" in
  *[!0-9a-f]*|'')
    echo "tree-key: internal error: malformed fingerprint '$key'" >&2
    exit 1
    ;;
esac
printf '%s\n' "$key"
