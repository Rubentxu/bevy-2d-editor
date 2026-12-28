#!/usr/bin/env bash
# build-game.sh — developer wrapper for editor-build-cli (TASK-580).
# Ensures the precompiled play-window template exists ONCE (dev
# convenience only), then delegates the assembly to
# editor-build-cli. The build itself never compiles the template
# per project: both projects in the TASK-580 evidence reuse the
# same template file (same SHA-256 in both BUILD-INFO.json).
#
# TASK-607 (L17-10): template resolution happens BEFORE any cargo
# invocation. Precedence: explicit --template <path> (authoritative,
# never compiled), then $BEVY2D_PLAYER_TEMPLATE (also explicit, never
# compiled), then the default $CARGO_TARGET_DIR/release/play-window
# (compiled once only when missing).
# TASK-649 (R24-07): this script only LOCATES or COMPILES the
# template; it never probes it. The single capability probe lives
# in editor-build-cli (`probe_template`: executable file answering
# --help as play-window, ONE run under a 10 s deadline with
# process-group cleanup) as step 1 of the build, before any
# packaging — so CLI, GUI and this script share one --help per
# build and one early `incompatible_template` diagnostic, and a
# slow template leaves no pending process nor partial package.
# Three timings are recorded separately and printed as one line:
#   queue=<ms>    template resolution (pre-cargo wait; the probe runs inside build=)
#   compile=<ms>  release template build (0 when the template was explicit)
#   build=<ms>    editor-build-cli assembly run (includes its single probe)
#
# Usage: scripts/build-game.sh build --project-dir <dir> --out <dir> [más flags de editor-build-cli]
# Template override: BEVY2D_PLAYER_TEMPLATE=<host path> (or --template <path>)
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "build-game: ERROR $*" >&2; exit 2; }
now_ms() { echo $(( $(date +%s%N) / 1000000 )); }

[ "${1:-}" = "build" ] || fail "uso: scripts/build-game.sh build --project-dir <dir> --out <dir> [--template <path>] [--run]"

T_START="$(now_ms)"
TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

# TASK-607 AC4: resolve the EXPLICIT template before Cargo. Parse
# --template (space and = forms) out of "$@" without invoking cargo.
EXPLICIT_TEMPLATE=""
PREV=""
for ARG in "$@"; do
  case "$ARG" in
    --template=*) EXPLICIT_TEMPLATE="${ARG#--template=}"; [ -n "$EXPLICIT_TEMPLATE" ] || fail "--template vacío; pasa una ruta de plantilla válida" ;;
    *) if [ "$PREV" = "--template" ]; then EXPLICIT_TEMPLATE="$ARG"; fi ;;
  esac
  PREV="$ARG"
done
if [ "$PREV" = "--template" ]; then fail "--template sin ruta; uso: --template <path>"; fi

TEMPLATE=""
TEMPLATE_SOURCE=""
if [ -n "$EXPLICIT_TEMPLATE" ]; then
  TEMPLATE="$EXPLICIT_TEMPLATE"; TEMPLATE_SOURCE="explicit"
elif [ -n "${BEVY2D_PLAYER_TEMPLATE:-}" ]; then
  TEMPLATE="$BEVY2D_PLAYER_TEMPLATE"; TEMPLATE_SOURCE="env"
fi

# TASK-649: NO probe here. editor-build-cli probes the template
# exactly once (10 s deadline + process-group cleanup) as step 1
# of the build; probing here too would run `--help` twice per
# build and split the diagnostic between two implementations.

COMPILE_MS=0
if [ -z "$TEMPLATE" ]; then
  TEMPLATE="$TARGET_DIR/release/play-window"
  TEMPLATE_SOURCE="default"
  if [ ! -x "$TEMPLATE" ]; then
    echo "build-game: plantilla play-window ausente en $TEMPLATE; compilándola una vez (plantilla, no por proyecto)..." >&2
    T_COMPILE_START="$(now_ms)"
    cargo build --release -p editor-bevy --bin play-window
    COMPILE_MS=$(( $(now_ms) - T_COMPILE_START ))
    TEMPLATE_SOURCE="compiled"
  fi
fi
QUEUE_MS=$(( $(now_ms) - T_START - COMPILE_MS ))
[ "$QUEUE_MS" -ge 0 ] || QUEUE_MS=0
echo "build-game: plantilla $TEMPLATE (source=$TEMPLATE_SOURCE; sondeo único en editor-build-cli)" >&2

CLI="$TARGET_DIR/debug/editor-build-cli"
EXTRA=()
if [ -z "$EXPLICIT_TEMPLATE" ]; then
  EXTRA+=(--template "$TEMPLATE")
fi
T_BUILD_START="$(now_ms)"
RC=0
if [ -x "$CLI" ]; then
  "$CLI" "$@" "${EXTRA[@]}" || RC=$?
else
  cargo run -q -p editor-application --bin editor-build-cli -- "$@" "${EXTRA[@]}" || RC=$?
fi
BUILD_MS=$(( $(now_ms) - T_BUILD_START ))
echo "build-game: timings queue=${QUEUE_MS}ms compile=${COMPILE_MS}ms build=${BUILD_MS}ms template=$TEMPLATE source=$TEMPLATE_SOURCE" >&2
exit "$RC"
