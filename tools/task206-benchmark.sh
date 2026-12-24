#!/bin/sh
# TASK-206 benchmark legs (demo + product play-scene). Full focal-test
# commands and times: docs/composable-acceptance.md section 3.
# Always: CARGO_TARGET_DIR=$PWD/target (worktree-local target).
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

bld rust cargo build -p editor-application --bin editor-sdk-server
bld rust cargo build -p examples-bevy-harness --bin play-scene

echo "== build_demo from empty (md5 vs committed) =="
TMPD=$(mktemp -d)
python3 examples/composable-demo/build_demo.py --project-dir "$TMPD" \
  --server "$CARGO_TARGET_DIR/debug/editor-sdk-server"
md5sum examples/composable-demo/scenes/*.scene.json "$TMPD"/scenes/*.scene.json

echo "== verify.py 7 cases =="
python3 examples/composable-demo/verify.py \
  --play-scene "$CARGO_TARGET_DIR/debug/play-scene"

echo "== Forest Adventure via product play-scene =="
"$CARGO_TARGET_DIR/debug/play-scene" \
  --scene examples/forest-adventure/scenes/level1.scene.json \
  --script examples/forest-adventure/scripts/win.txt || true
"$CARGO_TARGET_DIR/debug/play-scene" \
  --scene examples/forest-adventure/scenes/level1.scene.json \
  --script examples/forest-adventure/scripts/lose-hazard.txt || true
"$CARGO_TARGET_DIR/debug/play-scene" \
  --scene examples/forest-adventure/scenes/level1.scene.json \
  --script examples/forest-adventure/scripts/lose-enemy.txt || true
