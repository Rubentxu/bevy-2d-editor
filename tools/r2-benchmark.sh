#!/usr/bin/env bash
# TASK-202 benchmark: timed focal R2 checks (warm cache unless noted).
# Usage: bash tools/r2-benchmark.sh [workdir]
# Every cargo run goes through `bld rust` (bounded slice). No workspace tests.
set -u
cd "$(dirname "$0")/.." || exit 1
TMP="${1:-$(mktemp -d /tmp/r2-bench-XXXXXX)}"
mkdir -p "$TMP"
timed() {
  local label="$1"; shift
  local s e
  s=$(date +%s)
  "$@" > "$TMP/$(echo "$label" | tr ' /' '__').log" 2>&1
  local rc=$?
  e=$(date +%s)
  echo "$label wall_s=$((e-s)) exit=$rc log=$TMP/$(echo "$label" | tr ' /' '__').log"
}
echo "machine: $(uname -srm) cores=$(nproc) head=$(git rev-parse --short HEAD)"
timed "capability_inventory+passport" bld rust cargo test -p editor-protocol --test capability_inventory --test capability_passport
timed "forest_adventure" bld rust cargo test -p editor-application --test forest_adventure
timed "differential_contract" bld rust cargo test -p editor-application --test differential_contract
timed "code_mode_nonignored" bld rust cargo test -p editor-application --test code_mode
timed "shared_runtime_equivalence_ignored" bld rust cargo test -p examples-bevy-harness --test shared_runtime_equivalence -- --ignored
timed "production_render_ignored" bld rust cargo test -p examples-bevy-harness --test production_render -- --ignored --nocapture
timed "mcp_stdio" bld rust cargo test -p editor-application --test mcp_stdio
timed "scene_cli" bld rust cargo test -p editor-application --test scene_cli
timed "sdk_persistent_server" bld rust cargo test -p editor-application --test sdk_persistent_server
timed "source_files_cache" bld rust cargo test -p editor-application --test source_files_cache
timed "logic_animation_cli" bld rust cargo test -p editor-application --test logic_animation_cli
timed "orphans" node tools/pipeline-inventory/orphans.mjs
timed "pipelinek_validate_contracts" pipelinek validate --compile-only pipelines/gates/contracts.pipeline.kts
# build_game from empty into a temp project (needs prebuilt editor-sdk-server)
SERVER="${EDITOR_SDK_SERVER:-/var/mnt/DiscoChino2-fast/cargo-targets/debug/editor-sdk-server}"
if [ -x "$SERVER" ]; then
  timed "build_game_from_empty" python3 examples/forest-adventure/build_game.py --project-dir "$TMP/forest" --server "$SERVER"
  for f in scenes/level1.scene.json scenes/level2.scene.json scenes/level3.scene.json; do
    cmp -s "examples/forest-adventure/$f" "$TMP/forest/$f" && echo "cmp $f IDENTICAL" || echo "cmp $f DIFFERS"
  done
else
  echo "build_game_from_empty SKIPPED (no server at $SERVER)"
fi
echo "done tmp=$TMP"
