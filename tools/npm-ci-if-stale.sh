#!/usr/bin/env bash
# TASK-396: run `npm ci` only when package.json/package-lock.json changed
# since the last install (key in node_modules/.pipeline-key). Run from the
# directory holding the manifests (pipeline dir() blocks use bash ../npm-ci-if-stale.sh).
# Any failure (missing manifests, npm ci) exits nonzero and writes no key.
#
# TASK-516: a matching key alone does not prove a *complete* tree. An
# interrupted `npm ci` can leave node_modules half-installed behind a
# valid key (missing .bin links, truncated packages, no hidden lock),
# and the old helper then skipped the repair forever while downstream
# stages failed ambiguously. So a warm key must also pass a cheap
# completeness postcondition over what the gates actually consume,
# derived from the manifests in this directory:
#   - node_modules/.package-lock.json present, non-empty and coherent
#     (it names the required packages) -- proof an install finished;
#   - @playwright/test (when declared): package.json, cli.js and the
#     .bin/playwright link the discovery stage executes;
#   - vite (when declared): package.json, bin/vite.js and .bin/vite.
# Repair is minimal and explicit:
#   - only a .bin link missing (package files present) -> recreate
#     that symlink, no `npm ci`;
#   - anything else (truncated package, missing hidden lock, missing
#     .bin directory) -> one `npm ci` from the lock, motive logged.
# After any install the postcondition is re-checked; if it still
# fails, or `npm ci` itself fails, the script exits nonzero with a
# named diagnostic and leaves NO key behind (no valid evidence for a
# broken tree). A healthy warm tree performs no install at all.
set -eo pipefail
k=$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64)

needs_playwright=0
grep -q '"@playwright/test"' package.json && needs_playwright=1 || true
needs_vite=0
grep -q '"vite"[[:space:]]*:' package.json && needs_vite=1 || true

missing=()
completeness() {
  missing=()
  [ -d node_modules ] || missing+=("node_modules")
  [ -d node_modules/.bin ] || missing+=("node_modules/.bin (directory)")
  if [ -s node_modules/.package-lock.json ]; then
    if [ "$needs_playwright" = 1 ] && ! grep -q '"node_modules/@playwright/test"' node_modules/.package-lock.json; then
      missing+=("node_modules/.package-lock.json (no @playwright/test entry)")
    fi
  else
    missing+=("node_modules/.package-lock.json")
  fi
  if [ "$needs_playwright" = 1 ]; then
    [ -s node_modules/@playwright/test/package.json ] || missing+=("node_modules/@playwright/test/package.json")
    [ -s node_modules/@playwright/test/cli.js ] || missing+=("node_modules/@playwright/test/cli.js")
    [ -x node_modules/.bin/playwright ] || missing+=("node_modules/.bin/playwright")
  fi
  if [ "$needs_vite" = 1 ]; then
    [ -s node_modules/vite/package.json ] || missing+=("node_modules/vite/package.json")
    [ -s node_modules/vite/bin/vite.js ] || missing+=("node_modules/vite/bin/vite.js")
    [ -x node_modules/.bin/vite ] || missing+=("node_modules/.bin/vite")
  fi
}

only_bin_links_missing() {
  [ "${#missing[@]}" -gt 0 ] || return 1
  local m
  for m in "${missing[@]}"; do
    case "$m" in
      "node_modules/.bin/playwright"|"node_modules/.bin/vite") ;;
      *) return 1 ;;
    esac
  done
  return 0
}

recreate_bin_links() {
  local m
  for m in "${missing[@]}"; do
    case "$m" in
      "node_modules/.bin/playwright") ln -sf ../@playwright/test/cli.js node_modules/.bin/playwright ;;
      "node_modules/.bin/vite") ln -sf ../vite/bin/vite.js node_modules/.bin/vite ;;
    esac
  done
}

install_from_lock() {
  # Never leave evidence for the tree being replaced: if the install
  # fails or the result is still incomplete, no key may survive.
  rm -f node_modules/.pipeline-key
  npm ci
  completeness
  if [ "${#missing[@]}" -gt 0 ]; then
    echo "npm ci completed but node_modules is still incomplete (TASK-516); missing: ${missing[*]}" >&2
    echo "refusing to write a valid .pipeline-key for a broken tree; fix the install and re-run this helper" >&2
    exit 1
  fi
  printf '%s\n' "$k" > node_modules/.pipeline-key
}

if [ "$(cat node_modules/.pipeline-key 2>/dev/null)" = "$k" ]; then
  completeness
  if [ "${#missing[@]}" = 0 ]; then
    echo 'node_modules key match, skipping npm ci'
  elif only_bin_links_missing; then
    echo "node_modules key match but tree incomplete (TASK-516); missing: ${missing[*]}; recreating .bin link(s) without npm ci"
    recreate_bin_links
    completeness
    if [ "${#missing[@]}" = 0 ]; then
      echo 'repaired missing .bin link(s); no npm ci needed'
    else
      echo "still incomplete after .bin repair (TASK-516); missing: ${missing[*]}; falling back to npm ci from the lock" >&2
      install_from_lock
    fi
  else
    echo "node_modules key match but tree incomplete (TASK-516); missing: ${missing[*]}; running npm ci once from the lock to repair"
    install_from_lock
  fi
else
  install_from_lock
fi
