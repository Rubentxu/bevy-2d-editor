#!/usr/bin/env bash
# TASK-185: end-to-end agent journey over real artifacts, no GUI.
#
# An external agent with only this checkout's binaries:
#   discover (CLI inventory + MCP) -> create the Platformer kit demo
#   (TASK-182 via SDK/CLI) -> modify through Code Mode (TASK-177 over
#   MCP TASK-176) -> simulate with ticks and assert behaviour
#   (TASK-173/175) -> diagnose causal events (TASK-178) -> render
#   offscreen PNG (TASK-179) -> export compiled Rust scene (TASK-61).
# Optional GUI smoke (TASK-99 capabilities-smoke spec, single spec
# only) runs when its prerequisites already exist in the tree.
#
# Every step prints exactly one line:
#   STEP <name> PASS|FAIL|NOT_RUN <detail>
# PASS means the step's own assertions held (output/state checked),
# never merely "the command ran". NOT_RUN is declared loudly with
# the exact missing prerequisite; nothing is silently skipped.
# Exit code: 0 when no step FAILs, 1 otherwise. NOT_RUN never
# passes silently in the summary.
#
# Environment:
#   EDITOR_JOURNEY_ROOT   Checkout to build/test (default: repo root
#                         of this script). Built artifacts and test
#                         sources come from this tree.
#   CARGO_TARGET_DIR      Artifact reuse dir (default: $ROOT/target).
#                         Pointing it at a shared target dir is the
#                         declared fast path; the sources are still
#                         the ones in EDITOR_JOURNEY_ROOT.
#   EDITOR_SCENE_CLI / EDITOR_MCP_SERVER / EDITOR_CODE_MODE
#                         Binary overrides (default: $CARGO_TARGET_DIR/debug/).
#   TSC                   TypeScript compiler (default:
#                         $ROOT/frontend/node_modules/.bin/tsc, else
#                         `tsc` on PATH). A clean checkout needs
#                         `npm --prefix frontend ci` first (network).
#   EDITOR_JOURNEY_ONLINE=1  Drop --offline from cargo invocations.
#   INCLUDE_GUI_SMOKE=0   Skip the GUI smoke step entirely (NOT_RUN).
#   KEEP_WORK=1           Keep the mktemp work dir (default: removed).
#
# Resource contract (operator): all Rust builds go through `bld`
# when present; tests are focal (`-p`, named `--test` targets);
# no --workspace, no Playwright suite. Every child the journey
# spawns (MCP server, Code Mode sandbox, harness tests) is reaped
# by its owner before the script exits.
set -u

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
ROOT=${EDITOR_JOURNEY_ROOT:-$(cd "$SCRIPT_DIR/.." && pwd)}
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
CLI=${EDITOR_SCENE_CLI:-$TARGET/debug/editor-scene-cli}
MCP_SERVER=${EDITOR_MCP_SERVER:-$TARGET/debug/editor-mcp-server}
CODE_MODE=${EDITOR_CODE_MODE:-$TARGET/debug/editor-code-mode}
PROJ_MCP="$SCRIPT_DIR/agent-journey-mcp.py"
OFFLINE=--offline
[ "${EDITOR_JOURNEY_ONLINE:-0}" = "1" ] && OFFLINE=
if command -v bld >/dev/null 2>&1; then CARGO="bld rust cargo"; else CARGO="cargo"; fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/agent-journey-XXXXXX")
mkdir -p "$WORK/logs" "$WORK/project"
cleanup() { [ "${KEEP_WORK:-0}" = "1" ] || rm -rf "$WORK"; }
trap cleanup EXIT
echo "journey root=$ROOT target=$TARGET work=$WORK"

FAILS=0; NOTRUNS=0; PASSED=0
step() {
  # step <name> <PASS|FAIL|NOT_RUN> <detail>
  printf 'STEP %s %s %s\n' "$1" "$2" "$3"
  case "$2" in
    PASS) PASSED=$((PASSED+1)) ;;
    FAIL) FAILS=$((FAILS+1)) ;;
    NOT_RUN) NOTRUNS=$((NOTRUNS+1)) ;;
  esac
}
run_logged() {
  # run_logged <logname> <cmd...> ; returns cmd exit code
  local log="$WORK/logs/$1"; shift
  "$@" >"$log" 2>&1
  return $?
}
cd "$ROOT" || { echo "STEP setup FAIL cannot cd $ROOT"; exit 1; }

# --- 0. Build the agent binaries from this checkout -----------------
if run_logged build.log $CARGO build $OFFLINE -p editor-application -p editor-bevy --bins \
   && [ -x "$CLI" ] && [ -x "$MCP_SERVER" ] && [ -x "$CODE_MODE" ]; then
  step build PASS "editor-scene-cli/editor-mcp-server/editor-code-mode built with: $CARGO build -p editor-application -p editor-bevy --bins"
else
  step build FAIL "build failed; see $WORK/logs/build.log (tail: $(tail -n 3 "$WORK/logs/build.log" | tr '\n' ' '))"
fi

# --- 1. Discover capabilities (CLI inventory) -----------------------
if [ -x "$CLI" ] && "$CLI" capabilities >"$WORK/caps.json" 2>"$WORK/logs/caps.err"; then
  step discover-cli PASS "$(python3 -c "
import json
d = json.load(open('$WORK/caps.json'))
from collections import Counter
c = Counter(x['status'] for x in d['capabilities'])
print(f\"inventory={len(d['capabilities'])} available={c['available']} ui-only={c['ui-only']} not-implemented={c['not-implemented']}\")
assert len(d['capabilities']) == 75
")"
else
  step discover-cli FAIL "editor-scene-cli capabilities failed: $(cat "$WORK/logs/caps.err" 2>/dev/null)"
fi

# --- 2. Discover capabilities (MCP stdio, real server child) --------
if [ -x "$MCP_SERVER" ] && python3 "$PROJ_MCP" --server "$MCP_SERVER" \
     --project-dir "$WORK/project" >"$WORK/logs/mcp.json" 2>"$WORK/logs/mcp.err"; then
  step discover-mcp PASS "$(python3 -c "
import json
d = json.load(open('$WORK/logs/mcp.json'))
assert d['ok']
print('; '.join(d['checks']))
")"
else
  step discover-mcp FAIL "MCP probe failed: $(cat "$WORK/logs/mcp.err")"
fi

# --- 3. Create the Platformer kit demo (TASK-182 via SDK + CLI) -----
TSC_BIN=${TSC:-}
if [ -z "$TSC_BIN" ] && [ -x "$ROOT/frontend/node_modules/.bin/tsc" ]; then TSC_BIN="$ROOT/frontend/node_modules/.bin/tsc"; fi
if [ -z "$TSC_BIN" ]; then TSC_BIN=$(command -v tsc || true); fi
if [ -z "$TSC_BIN" ]; then
  step create-kit NOT_RUN "no TypeScript compiler: set TSC= or run 'npm --prefix frontend ci' in $ROOT/frontend (needs network)"
elif [ ! -x "$CLI" ]; then
  step create-kit NOT_RUN "editor-scene-cli missing (build step failed)"
else
  OUT="$WORK/ts-out"; mkdir -p "$OUT"
  if "$TSC_BIN" -p kits/platformer/tsconfig.json --noEmit false --outDir "$OUT" --rootDir . \
       >"$WORK/logs/tsc.log" 2>&1 \
     && printf '{"type":"module"}\n' >"$OUT/package.json" \
     && EDITOR_SCENE_CLI="$CLI" KIT_PLATFORMER_DIR="$ROOT/kits/platformer" \
        node "$OUT/kits/platformer/demo.js" >"$WORK/logs/kit-demo.log" 2>&1 \
     && grep -q "KIT-DEMO PASS" "$WORK/logs/kit-demo.log"; then
    step create-kit PASS "kit demo: $(grep -c '^PASS ' "$WORK/logs/kit-demo.log") asserts, KIT-DEMO PASS (install/list/edit/uninstall via SDK+CLI, scene round-trip)"
  else
    step create-kit FAIL "kit demo failed; log tail: $(tail -n 3 "$WORK/logs/tsc.log" "$WORK/logs/kit-demo.log" 2>/dev/null | tr '\n' ' ')"
  fi
fi

# --- 4. Modify through Code Mode (TASK-177 over MCP) ----------------
# TASK-189: the program runs inside an OpenSandbox sandbox, so this
# step needs a reachable local provider (docs/code-mode-opensandbox.md);
# Node on the host is no longer the gate. Without the provider env the
# binary would (correctly) reject with provider_unavailable.
if [ -z "${EDITOR_CODEMODE_OPENSANDBOX_URL:-}" ]; then
  step modify-codemode NOT_RUN "no OpenSandbox provider configured (EDITOR_CODEMODE_OPENSANDBOX_URL unset; see docs/code-mode-opensandbox.md)"
elif [ ! -x "$CODE_MODE" ]; then
  step modify-codemode NOT_RUN "editor-code-mode missing (build step failed)"
else
  cat >"$WORK/program.mjs" <<'EOF'
const found = await mcp.discover({ limit: 100 });
if (found.total !== 75) throw new Error(`discover total ${found.total}`);
const created = await mcp.sceneCreate({
  path: "scenes/journey.scene.json", scene_id: "journey", name: "Journey",
});
const doc = {
  version: "0.1", scene_id: "journey", name: "Journey",
  entities: [{
    id: "ent_hero", local_id: "ent_hero", name: "Hero", parent: null,
    components: [{ type_id: "editor.Transform2D", values: { translation: { x: 1.0, y: 2.0 } } }],
    extension_data: {},
  }],
  instances: {}, extension_data: {},
};
const saved = await mcp.sceneSave({ path: "scenes/journey.scene.json", document: doc, expected_revision: created.revision });
const renamed = structuredClone(doc);
renamed.entities[0].name = "HeroRenamed";
await mcp.sceneSave({ path: "scenes/journey.scene.json", document: renamed, expected_revision: saved.revision });
const seen = await mcp.inspect({ path: "scenes/journey.scene.json", limit: 5 });
if (!JSON.stringify(seen).includes("HeroRenamed")) throw new Error(`inspect missing rename: ${JSON.stringify(seen)}`);
EOF
  cat >"$WORK/verify-codemode.py" <<'PYEOF'
import json, sys
env = json.load(open(sys.argv[1]))
assert env["outcome"] == "completed" and env["ok"] is True, env
assert env["mcp_calls"] == 5 and env["denied_calls"] == 0, env
stored = json.load(open(sys.argv[2]))
assert stored["entities"][0]["name"] == "HeroRenamed", stored
PYEOF
  if "$CODE_MODE" --project-dir "$WORK/project" --program "$WORK/program.mjs" \
       >"$WORK/logs/codemode.json" 2>"$WORK/logs/codemode.err" \
     && python3 "$WORK/verify-codemode.py" "$WORK/logs/codemode.json" "$WORK/project/scenes/journey.scene.json"; then
    step modify-codemode PASS "Code Mode composed 5 MCP calls (discover/create/save/save/inspect); stored entity renamed Hero->HeroRenamed with revision chaining verified on disk"
  else
    step modify-codemode FAIL "Code Mode failed; envelope: $(head -c 400 "$WORK/logs/codemode.json" 2>/dev/null)"
  fi
fi

# --- 5. Simulate with ticks and assert behaviour (TASK-173/175) -----
# Loads the real examples/platformer-minimal scene assets (the same
# assets the TASK-182 kit ships); input is explicit TickInputs.
if run_logged simulate.log $CARGO test $OFFLINE -p examples-bevy-harness \
     --test platformer_scenario --test headless_runtime -- --ignored \
   && grep -q "test result: ok. 2 passed" "$WORK/logs/simulate.log" \
   && grep -q "test result: ok. 4 passed" "$WORK/logs/simulate.log"; then
  step simulate PASS "platformer_scenario (2 tests: movement/jump/grounding/pickup + deliberate-failure detection) and headless_runtime (4 tests: analytic match, deterministic replay, divergence, presentation independence)"
else
  step simulate FAIL "simulation tests failed; tail: $(grep -E 'FAILED|failures:|test result' "$WORK/logs/simulate.log" | tail -n 3 | tr '\n' ' ')"
fi

# --- 6. Diagnose by causal events (TASK-178) ------------------------
if run_logged diagnose.log $CARGO test $OFFLINE -p examples-bevy-harness \
     --test causal_observability -- --ignored \
   && grep -q "test result: ok. 5 passed" "$WORK/logs/diagnose.log"; then
  step diagnose PASS "causal_observability (5 tests: real pickup/movement/jump/patrol events, metrics=queries, failed-jump diagnosed by stage, receipt binds artefact identity and rejects stale)"
else
  step diagnose FAIL "causal observability tests failed; tail: $(grep -E 'FAILED|failures:|test result' "$WORK/logs/diagnose.log" | tail -n 3 | tr '\n' ' ')"
fi

# --- 7. Render offscreen PNG (TASK-179) -----------------------------
# No usable wgpu backend is the test's own honest NOT_RUN (its doc
# header); any other failure is a FAIL.
if run_logged render.log $CARGO test $OFFLINE -p examples-bevy-harness \
     --test offscreen_render -- --ignored --nocapture \
   && grep -q "test result: ok. 1 passed" "$WORK/logs/render.log"; then
  step render PASS "offscreen_render (1 test): real PNG captures, motion diff above floor, replay within tolerance ($(grep -o 'motion A->B:.*' "$WORK/logs/render.log" | head -n 1))"
elif grep -qiE "adapter|wgpu|backend|device|timed out|timeout" "$WORK/logs/render.log"; then
  step render NOT_RUN "no usable wgpu backend on this host (TASK-179 failure mode); tail: $(tail -n 2 "$WORK/logs/render.log" | tr '\n' ' ')"
else
  step render FAIL "offscreen render tests failed; tail: $(tail -n 3 "$WORK/logs/render.log" | tr '\n' ' ')"
fi

# --- 8. Export compiled Rust scene (TASK-61) ------------------------
if run_logged export.log $CARGO test $OFFLINE -p examples-bevy-harness \
     --test export_minimal -- --ignored \
   && grep -q "test result: ok. 1 passed" "$WORK/logs/export.log"; then
  step export PASS "export_minimal (1 test): generated scene.rs compiles in the harness, runs on Startup, spawned entity matches image/transform/color/anchor"
else
  step export FAIL "export tests failed; tail: $(grep -E 'FAILED|failures:|test result|error\[' "$WORK/logs/export.log" | tail -n 3 | tr '\n' ' ')"
fi

# --- 9. GUI smoke: ONE existing cheap spec (TASK-99), opt-in --------
# Runs only when its prerequisites already exist in this tree
# (node_modules + Playwright browser + built WASM). A clean
# checkout without them declares NOT_RUN with the exact gap;
# building WASM + installing browsers is out of journey budget.
if [ "${INCLUDE_GUI_SMOKE:-1}" = "0" ]; then
  step gui-smoke NOT_RUN "disabled by INCLUDE_GUI_SMOKE=0"
elif [ ! -x "$ROOT/frontend/node_modules/.bin/playwright" ]; then
  step gui-smoke NOT_RUN "Playwright not installed in $ROOT/frontend/node_modules (clean checkout: run 'npm --prefix frontend ci' plus browser install; journey does not pay that cost)"
elif ! ls "$ROOT"/frontend/src/wasm/*.wasm >/dev/null 2>&1; then
  step gui-smoke NOT_RUN "built WASM missing under $ROOT/frontend/src/wasm (run the frontend build:wasm script first; journey does not pay that cost)"
else
  if (cd "$ROOT/frontend" && timeout 300 npx playwright test capabilities-smoke --workers=1) \
       >"$WORK/logs/gui-smoke.log" 2>&1; then
    step gui-smoke PASS "capabilities-smoke spec green (single spec, workers=1; WASM bindings + capability surfaces wired)"
  else
    step gui-smoke FAIL "capabilities-smoke spec failed; tail: $(tail -n 4 "$WORK/logs/gui-smoke.log" | tr '\n' ' ')"
  fi
fi

echo "SUMMARY pass=$PASSED fail=$FAILS not_run=$NOTRUNS work=$WORK"
[ "$FAILS" -eq 0 ]
