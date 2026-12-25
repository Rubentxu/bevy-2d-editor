#!/usr/bin/env bash
# TASK-396: run `npm ci` only when package.json/package-lock.json changed
# since the last install (key in node_modules/.pipeline-key). Run from the
# directory holding the manifests (pipeline dir() blocks use bash ../npm-ci-if-stale.sh).
# Any failure (missing manifests, npm ci) exits nonzero and writes no key.
set -eo pipefail
k=$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64)
if [ "$(cat node_modules/.pipeline-key 2>/dev/null)" = "$k" ]; then
  echo 'node_modules key match, skipping npm ci'
else
  npm ci && printf '%s\n' "$k" > node_modules/.pipeline-key
fi
