#!/usr/bin/env bash
# comparar.sh — TASK-607 (L17-10, AC4): compare a from-scratch
# ("sin defaults") play-window template build against the current
# precompiled template. A clean build uses a fresh CARGO_TARGET_DIR
# and no BEVY2D_PLAYER_TEMPLATE / --template reuse, so the candidate
# is constructed by cargo alone; both binaries are then probed with
# the same identity rule as doctor::game_build::probe_template
# (executable file, --help exits 0 naming play-window). Byte digests
# are reported informationally (embedded target paths differ between
# builds); the verdict is identity match, never byte equality.
#
# Usage: tools/pipeline-inventory/comparar.sh [--skip-build] [--keep] [--current <path>]
#   --skip-build  probe only the current template (clean build NOT_RUN)
#   --keep        keep the temp clean-build target dir (default: removed)
# Timings are printed separately: queue (current probe), compile
# (clean cargo build), probe (candidate probe + verdict).
set -euo pipefail
cd "$(dirname "$0")/../.."

fail() { echo "comparar: ERROR $*" >&2; exit 2; }
now_ms() { echo $(( $(date +%s%N) / 1000000 )); }

SKIP_BUILD=0; KEEP=0; CURRENT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1 ;;
    --keep) KEEP=1 ;;
    --current) shift; [ $# -gt 0 ] || fail "--current sin ruta"; CURRENT="$1" ;;
    *) fail "uso: comparar.sh [--skip-build] [--keep] [--current <path>]" ;;
  esac
  shift
done

TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
[ -n "$CURRENT" ] || CURRENT="$TARGET_DIR/release/play-window"

probe() { # $1=label $2=path ; prints probe lines, returns 0 iff identifies
  local label="$1" path="$2"
  if [ ! -f "$path" ]; then echo "probe $label: MISSING $path"; return 1; fi
  if [ ! -x "$path" ]; then echo "probe $label: NOT-EXECUTABLE $path"; return 1; fi
  local help_out rc=0
  if command -v timeout >/dev/null 2>&1; then
    help_out="$(timeout 10 "$path" --help 2>&1)" || rc=$?
  else
    help_out="$("$path" --help 2>&1)" || rc=$?
  fi
  local sha="unavailable" bytes="?"
  if command -v sha256sum >/dev/null 2>&1; then sha="$(sha256sum "$path" | cut -d' ' -f1)"; fi
  bytes="$(stat -c %s "$path" 2>/dev/null || echo '?')"
  case "$help_out" in
    *play-window*)
      echo "probe $label: IDENTIFIES play-window path=$path bytes=$bytes sha256=$sha help_rc=$rc"
      return 0 ;;
    *)
      echo "probe $label: NOT-PLAY-WINDOW path=$path bytes=$bytes sha256=$sha help_rc=$rc"
      return 1 ;;
  esac
}

T0="$(now_ms)"
CURRENT_OK=1; probe current "$CURRENT" || CURRENT_OK=0
QUEUE_MS=$(( $(now_ms) - T0 ))
if [ "$CURRENT_OK" -ne 1 ]; then
  fail "plantilla actual no identificable en $CURRENT; compílala una vez con: cargo build --release -p editor-bevy --bin play-window"
fi

COMPILE_MS=0; BUILT=""
TMPROOT=""
if [ "$SKIP_BUILD" -eq 1 ]; then
  echo "comparar: clean build NOT_RUN (--skip-build); solo sonda de la plantilla actual"
else
  TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/comparar607-XXXXXX")"
  cleanup() { if [ "$KEEP" -ne 1 ] && [ -n "$TMPROOT" ]; then rm -rf "$TMPROOT"; fi; }
  trap cleanup EXIT
  echo "comparar: construyendo plantilla sin defaults en $TMPROOT/target (sin reutilizar target ni env)..." >&2
  T1="$(now_ms)"
  if command -v bld >/dev/null 2>&1; then
    env -u BEVY2D_PLAYER_TEMPLATE CARGO_TARGET_DIR="$TMPROOT/target" bld rust cargo build --release -p editor-bevy --bin play-window
  else
    env -u BEVY2D_PLAYER_TEMPLATE CARGO_TARGET_DIR="$TMPROOT/target" cargo build --release -p editor-bevy --bin play-window
  fi
  COMPILE_MS=$(( $(now_ms) - T1 ))
  BUILT="$TMPROOT/target/release/play-window"
fi

T2="$(now_ms)"
if [ -n "$BUILT" ]; then
  BUILT_OK=1; probe clean "$BUILT" || BUILT_OK=0
  if [ "$BUILT_OK" -eq 1 ]; then VERDICT="identity-match"; RC=0; else VERDICT="identity-MISMATCH"; RC=1; fi
else
  VERDICT="single-probe(skip-build)"; RC=0
fi
PROBE_MS=$(( $(now_ms) - T2 ))
echo "comparar: timings queue=${QUEUE_MS}ms compile=${COMPILE_MS}ms probe=${PROBE_MS}ms verdict=$VERDICT current=$CURRENT built=${BUILT:-none}"
exit "$RC"
