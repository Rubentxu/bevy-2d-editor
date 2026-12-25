#!/usr/bin/env bash
# TASK-396: working-tree fingerprint for pipeline receipts (TASK-296/390).
# Prints the 64-hex treeKey: sha256 over `git diff HEAD` plus, per untracked
# file (gitignore respected; frontend/target/ build residue excluded), a
# "<sha256(content)> <path>" line. Byte-identical to the former inline shell
# in quick/contracts and to scripts/backlog-close.mjs currentHeadAndTree().
# Exits 1 with the cause on stderr when the fingerprint cannot be computed;
# callers decide: strict stages abort, lenient stages fall back to a full run.
set -o pipefail
git rev-parse --git-dir >/dev/null 2>&1 || {
  echo "tree-key: not inside a git work tree; tree fingerprint NOT computed" >&2
  exit 1
}
{ git diff HEAD || exit 1; git ls-files --others --exclude-standard -z -- ':(exclude)frontend/target' | while IFS= read -r -d '' f; do [ -f "$f" ] || continue; h=$(sha256sum < "$f" | cut -d' ' -f1) || exit 1; printf '%s %s\n' "$h" "$f"; done; } | sha256sum | cut -c1-64
