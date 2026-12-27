#!/usr/bin/env bash
# build-game.sh — developer wrapper for editor-build-cli (TASK-580).
# Ensures the precompiled play-window template exists ONCE (dev
# convenience only), then delegates the assembly to
# editor-build-cli. The build itself never compiles the template
# per project: both projects in the TASK-580 evidence reuse the
# same template file (same SHA-256 in both BUILD-INFO.json).
#
# Usage: scripts/build-game.sh build --project-dir <dir> --out <dir> [más flags de editor-build-cli]
# Template override: BEVY2D_PLAYER_TEMPLATE=<host path>
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "build-game: ERROR $*" >&2; exit 2; }

[ "${1:-}" = "build" ] || fail "uso: scripts/build-game.sh build --project-dir <dir> --out <dir> [--template <path>] [--run]"

TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
TEMPLATE="${BEVY2D_PLAYER_TEMPLATE:-$TARGET_DIR/release/play-window}"

if [ ! -x "$TEMPLATE" ]; then
  echo "build-game: plantilla play-window ausente en $TEMPLATE; compilándola una vez (plantilla, no por proyecto)..." >&2
  cargo build --release -p editor-bevy --bin play-window
fi
[ -x "$TEMPLATE" ] || fail "plantilla play-window sigue ausente en $TEMPLATE tras compilar; compila con: cargo build --release -p editor-bevy --bin play-window"

CLI="$TARGET_DIR/debug/editor-build-cli"
EXTRA=()
case " $* " in
  *" --template "*) : ;;  # explicit user template wins
  *) EXTRA+=(--template "$TEMPLATE") ;;
esac
if [ -x "$CLI" ]; then
  exec "$CLI" "$@" "${EXTRA[@]}"
fi
exec cargo run -q -p editor-application --bin editor-build-cli -- "$@" "${EXTRA[@]}"
