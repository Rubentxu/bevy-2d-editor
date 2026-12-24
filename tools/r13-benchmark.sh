#!/bin/sh
# TASK-246 (R13) benchmark legs: Composition Lab from empty + verify
# via product play-scene. Focal cargo commands and observed times:
# docs/agent-first-r3-acceptance.md section 4.
# Always: CARGO_TARGET_DIR=$PWD/target (worktree-local target), never
# bare `cargo test --workspace`. editor-bevy suites need the ALSA
# shim: PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx (see acceptance doc).
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

bld rust cargo build -p editor-application --bin editor-sdk-server
bld rust cargo build -p examples-bevy-harness --bin play-scene

echo "== build_lab from empty (md5 vs committed) =="
TMPD=$(mktemp -d)
python3 examples/composition-lab/build_lab.py --project-dir "$TMPD" \
  --server "$CARGO_TARGET_DIR/debug/editor-sdk-server"
md5sum examples/composition-lab/scenes/composition-lab.scene.json \
  "$TMPD/scenes/composition-lab.scene.json"
cmp examples/composition-lab/scenes/composition-lab.scene.json \
  "$TMPD/scenes/composition-lab.scene.json" && echo "CMP IDENTICAL"

echo "== verify.py 5 cases via play-scene (committed scene) =="
python3 examples/composition-lab/verify.py \
  --play-scene "$CARGO_TARGET_DIR/debug/play-scene"

echo "== play-scene WIN on the reconstructed scene =="
"$CARGO_TARGET_DIR/debug/play-scene" \
  --scene "$TMPD/scenes/composition-lab.scene.json" \
  --script examples/composition-lab/scripts/win.txt

echo "== orphan inventory + wasm-build fixture tests =="
node tools/pipeline-inventory/orphans.mjs
node --test tools/wasm-build/wasm-build.test.mjs
