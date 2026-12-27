#!/usr/bin/env bash
# Real start-up smoke of a release candidate on the declared minimum
# Linux platform (TASK-521 / DIST-02).
#
# Usage: scripts/smoke-baseline.sh <candidate-dir>
#   <candidate-dir> = dist/candidates/<candidate-id> from TASK-520
#   (contains CANDIDATE-MANIFEST.json). Only the native-package artifact
#   declared in the manifest is extracted and executed — the manifest is
#   the selection frontier, there is no glob/first-pick.
#
# The extracted binaries run inside a clean Ubuntu 24.04 LTS container
# (glibc 2.39, image pinned by digest) with --network none, no compiler,
# no checkout: only the candidate bytes are mounted read-only. That is
# the environment a user on the minimum platform provides. Per binary
# the same start-up contract as scripts/verify-release-candidate.sh is
# probed (--help/--version for clap tools; no-args exit-2 JSON usage
# error for editor-doctor-cli / editor-playtest-cli). A binary whose
# loader rejects it (e.g. "version GLIBC_2.43 not found") FAILs with that
# literal cause named; any FAIL exits non-zero and invalidates the
# candidate for the minimum platform.
#
# Prints one `BASELINE-SMOKE <binary> PASS|FAIL <detail>` line per binary
# plus the container's `ldd --version` line. Informational host results
# never substitute this baseline run (AC #3).
set -u

CAND="${1:-}"
IMAGE="ubuntu:24.04@sha256:2cdbdced2e493da98397988c0b9d4da21e8d4e4294a9bda51ee17d2df95e246a"

if [ -z "$CAND" ] || [ ! -f "$CAND/CANDIDATE-MANIFEST.json" ]; then
  echo "smoke-baseline: ERROR explicit candidate dir containing CANDIDATE-MANIFEST.json is required" >&2
  echo "smoke-baseline: usage: scripts/smoke-baseline.sh dist/candidates/<candidate-id>" >&2
  exit 2
fi
command -v python3 >/dev/null || { echo "smoke-baseline: python3 is required" >&2; exit 2; }

NATIVE_FILE="$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(next(a["file"] for a in m["artifacts"] if a["role"]=="native-package"))' "$CAND/CANDIDATE-MANIFEST.json")"
[ -n "$NATIVE_FILE" ] && [ -f "$CAND/$NATIVE_FILE" ] || { echo "smoke-baseline: ERROR native-package artifact not found in manifest" >&2; exit 2; }

if command -v podman >/dev/null 2>&1; then
  ENG=(podman); USERNS=(--userns=keep-id); Z=":z"; RO=":ro,z"
elif command -v docker >/dev/null 2>&1; then
  ENG=(docker); USERNS=(--user "$(id -u):$(id -g)"); Z=""; RO=":ro"
else
  # No container engine: this check is NOT_RUN, never a PASS (task rule).
  echo "BASELINE-SMOKE baseline NOT_RUN no podman/docker available on this host"
  echo "BASELINE-SMOKE exact-command: bash scripts/smoke-baseline.sh $CAND"
  exit 3
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
tar -xzf "$CAND/$NATIVE_FILE" -C "$WORK" || { echo "smoke-baseline: ERROR cannot extract $CAND/$NATIVE_FILE" >&2; exit 2; }
PKG_ROOT="$(find "$WORK" -maxdepth 2 -type d -name bin | head -n 1)"
[ -n "$PKG_ROOT" ] || { echo "smoke-baseline: ERROR no bin/ dir in extracted native package" >&2; exit 2; }
PKG_DIR="$(dirname "$PKG_ROOT")"
echo "smoke-baseline: candidate=$CAND artifact=$NATIVE_FILE engine=${ENG[0]} image=$IMAGE network=none"

"${ENG[@]}" run --rm --network none "${USERNS[@]}" \
  -v "$PKG_DIR:/opt/pkg$RO" \
  "$IMAGE" bash -c '
    set -u
    BIN=/opt/pkg/bin
    PASS=0; FAIL=0
    rep() { echo "BASELINE-SMOKE $1 $2 $3"; if [ "$2" = PASS ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); fi; }
    echo "container: $(ldd --version 2>&1 | head -n 1)"
    probe_help_version() { # $1=binary $2=version-required(1/0)
      b="$1"; out="$(timeout 10 "$BIN/$b" --help 2>&1)"; ec=$?
      if [ $ec -ne 0 ]; then rep "$b" FAIL "--help exit=$ec: $(printf "%s" "$out" | head -n 1)"; return; fi
      vout="$(timeout 10 "$BIN/$b" --version 2>&1)"; vec=$?
      if [ "$2" = 1 ] && [ $vec -ne 0 ]; then rep "$b" FAIL "--version exit=$vec: $(printf "%s" "$vout" | head -n 1)"; return; fi
      rep "$b" PASS "--help exit=0 --version exit=$vec ($(printf "%s" "$vout" | head -n 1))"
    }
    probe_noargs() { # editor-doctor-cli / editor-playtest-cli usage contract
      b="$1"; out="$(timeout 10 "$BIN/$b" 2>&1 >/dev/null)"; ec=$?
      if [ $ec -eq 2 ] && printf "%s" "$out" | grep -q "\"ok\": *false"; then
        rep "$b" PASS "no-args usage error exit=2 ok:false JSON"
      else
        rep "$b" FAIL "no-args exit=$ec out=$(printf "%s" "$out" | head -n 1)"
      fi
    }
    for spec in "editor-scene-cli 1" "editor-mcp-server 1" "editor-sdk-server 1" "editor-code-mode 1" "play-scene 0" "ai-proxy 0"; do
      set -- $spec; probe_help_version "$1" "$2"
    done
    probe_noargs editor-doctor-cli
    probe_noargs editor-playtest-cli
    echo "BASELINE-SMOKE summary PASS=$PASS FAIL=$FAIL"
    [ "$FAIL" -eq 0 ]
  '
ec=$?
if [ $ec -ne 0 ]; then
  echo "smoke-baseline: FAIL candidate does not start on Ubuntu 24.04 LTS baseline (exit=$ec); cause named above" >&2
  exit 1
fi
echo "smoke-baseline: PASS all binaries start on Ubuntu 24.04 LTS (glibc 2.39)"
