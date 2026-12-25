#!/usr/bin/env bash
# Lane TASK-333: execute the 16 ignored OpenSandbox provider tests
# (editor-application code_mode 11 + generators 5) against a real
# local OpenSandbox server, in ONE command:
#
#   scripts/opensandbox-provider-tests.sh
#
# It discovers the already-installed opensandbox-server binary and
# docker images (no downloads; see docs/code-mode-opensandbox.md),
# writes a loopback-only sandbox.toml on a free port, starts the
# server, builds the TASK-195 SDK bundle when TASK195_SDK_BUNDLE_DIR
# is unset, freshens sibling binaries (TASK-326 prelude), runs both
# ignored suites, stops the server (and removes only the containers
# this run created), and writes a JSON evidence record.
#
# Evidence: OPENSANDBOX_EVIDENCE_OUT (default
# target/pipeline-receipts/opensandbox-provider-last-run.json) with
# server version, per-suite passed/failed counts and wall time.
#
# Overrides: OPENSANDBOX_SERVER_BIN, OPENSANDBOX_TEST_PORT (first
# free port from there, scanning +10), TASK189_TEST_OPENSANDBOX_API_KEY
# (synthetic loopback key by default, never a real secret),
# TASK195_SDK_BUNDLE_DIR, OPENSANDBOX_BUNDLE_DIR,
# OPENSANDBOX_LANE_WORKDIR, KEEP_SERVER=1 (leave server running;
# cleanup then only happens via the printed kill command).
#
# Exit: 0 = 16/16 passed; 1 = a suite failed; 2 = prerequisite
# missing (server binary, docker image, frontend node_modules) —
# the exact blocker is printed, nothing is downloaded.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 2
WORKDIR="${OPENSANDBOX_LANE_WORKDIR:-$(mktemp -d /tmp/opensandbox-lane.XXXXXXXX)}"
mkdir -p "$WORKDIR"
EVIDENCE_OUT="${OPENSANDBOX_EVIDENCE_OUT:-target/pipeline-receipts/opensandbox-provider-last-run.json}"
API_KEY="${TASK189_TEST_OPENSANDBOX_API_KEY:-task189-local-probe-key}"
SERVER_PID_FILE="$WORKDIR/server.pid"
SERVER_STARTED=0

log() { echo "[opensandbox-lane] $*"; }
die() { echo "BLOCKED opensandbox-lane: $*" >&2; exit 2; }

cleanup() {
  if [ "$SERVER_STARTED" = 1 ] && [ -f "$SERVER_PID_FILE" ]; then
    if [ "${KEEP_SERVER:-}" = "1" ]; then
      log "KEEP_SERVER=1: server left running; stop with: kill -- -\$(cat $SERVER_PID_FILE)"
    else
      kill -- -"$(cat "$SERVER_PID_FILE")" 2>/dev/null
      log "server stopped (pid group -\$(cat $SERVER_PID_FILE))"
      # Remove only containers created during this run.
      if [ -f "$WORKDIR/containers.before" ]; then
        docker ps -aq > "$WORKDIR/containers.after" 2>/dev/null || true
        comm -13 <(sort "$WORKDIR/containers.before") <(sort "$WORKDIR/containers.after") \
          | while read -r cid; do [ -n "$cid" ] && docker rm -f "$cid" >/dev/null 2>&1 || true; done
      fi
    fi
  fi
}
trap cleanup EXIT

# ── Prerequisites: server binary + docker images (no downloads) ──
SERVER_BIN="${OPENSANDBOX_SERVER_BIN:-}"
if [ -z "$SERVER_BIN" ]; then
  SERVER_BIN="$(ls -d "$HOME"/.cache/uv/archive-v0/*/bin/opensandbox-server 2>/dev/null | sort | head -n 1)"
fi
if [ -z "$SERVER_BIN" ] || [ ! -x "$SERVER_BIN" ]; then
  SERVER_BIN="$(command -v opensandbox-server 2>/dev/null || true)"
fi
[ -n "$SERVER_BIN" ] && [ -x "$SERVER_BIN" ] || die "opensandbox-server binary not found (looked in ~/.cache/uv/archive-v0/*/bin and PATH; override with OPENSANDBOX_SERVER_BIN)"
log "server binary: $SERVER_BIN"

command -v docker >/dev/null 2>&1 || die "docker CLI not found"
IMAGES="$(docker images --format '{{.Repository}}:{{.Tag}}' 2>/dev/null)" || die "docker daemon unreachable (docker images failed)"
for img in "opensandbox/execd:release-1.3.0" "opensandbox/egress:release-1.3.0" "node:latest"; do
  echo "$IMAGES" | grep -qx "$img" || die "required local docker image missing: $img (this lane never pulls; see docs/code-mode-opensandbox.md)"
done
log "docker images present: opensandbox/execd:release-1.3.0, opensandbox/egress:release-1.3.0, node:latest"
docker ps -aq > "$WORKDIR/containers.before" 2>/dev/null || true

# ── Free loopback port (scan from the requested base) ──
PORT=""
p="${OPENSANDBOX_TEST_PORT:-18089}"
while [ "$p" -lt $((${OPENSANDBOX_TEST_PORT:-18089} + 10)) ]; do
  if ! ss -ltn 2>/dev/null | grep -q ":${p}[[:space:]]"; then PORT="$p"; break; fi
  p=$((p + 1))
done
[ -n "$PORT" ] || die "no free loopback port in ${OPENSANDBOX_TEST_PORT:-18089}..+$(( ${OPENSANDBOX_TEST_PORT:-18089} + 9 ))"
log "port: $PORT (workdir: $WORKDIR)"

cat > "$WORKDIR/sandbox.toml" <<EOF
[server]
host = "127.0.0.1"
port = $PORT
api_key = "$API_KEY"
max_sandbox_timeout_seconds = 3600

[log]
level = "INFO"

[runtime]
type = "docker"
execd_image = "opensandbox/execd:release-1.3.0"

[storage]
allowed_host_paths = []

[store]
type = "sqlite"
path = "$WORKDIR/opensandbox.db"

[docker]
network_mode = "bridge"
port_range_min = 45000
port_range_max = 45100
publish_host = "127.0.0.1"
drop_capabilities = ["AUDIT_WRITE", "MKNOD", "NET_ADMIN", "NET_RAW", "SYS_ADMIN", "SYS_MODULE", "SYS_PTRACE", "SYS_TIME", "SYS_TTY_CONFIG"]
no_new_privileges = true
pids_limit = 256

[ingress]
mode = "direct"

[egress]
image = "opensandbox/egress:release-1.3.0"
mode = "dns"
readiness_timeout_seconds = 30.0

[renew_intent]
enabled = false
EOF

# ── Start server (detached, own process group; same launch as tests) ──
setsid -f sh -c 'echo $$ > "$1"; exec "$2" --config "$3"' _ "$SERVER_PID_FILE" "$SERVER_BIN" "$WORKDIR/sandbox.toml" \
  </dev/null >>"$WORKDIR/server.log" 2>&1
SERVER_STARTED=1
log "server starting (pid file: $SERVER_PID_FILE, log: $WORKDIR/server.log)"

HEALTHY=""
for _ in $(seq 1 60); do
  if curl -s -m 2 "http://127.0.0.1:$PORT/health" 2>/dev/null | grep -q healthy; then HEALTHY=1; break; fi
  sleep 1
done
if [ -z "$HEALTHY" ]; then
  echo "--- server.log tail ---" >&2; tail -n 30 "$WORKDIR/server.log" >&2
  die "server did not become healthy on http://127.0.0.1:$PORT within 60 s (see $WORKDIR/server.log)"
fi
SERVER_VERSION_JSON="$(curl -s -m 5 -H "OPEN-SANDBOX-API-KEY: $API_KEY" "http://127.0.0.1:$PORT/version" 2>/dev/null)"
SERVER_VERSION="$(echo "$SERVER_VERSION_JSON" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("version","unknown"))' 2>/dev/null || echo "unknown ($SERVER_VERSION_JSON)")"
log "server healthy on http://127.0.0.1:$PORT version=$SERVER_VERSION"

export TASK189_TEST_OPENSANDBOX_URL="http://127.0.0.1:$PORT"
export TASK189_TEST_OPENSANDBOX_API_KEY="$API_KEY"

# ── SDK bundle (TASK-195): build when the caller did not provide one ──
BUNDLE_SOURCE="caller TASK195_SDK_BUNDLE_DIR"
if [ -z "${TASK195_SDK_BUNDLE_DIR:-}" ] || [ ! -f "${TASK195_SDK_BUNDLE_DIR:-}/mcp-codemode-roundtrip.js" ]; then
  [ -x frontend/node_modules/.bin/tsc ] || die "frontend/node_modules/.bin/tsc missing; run: cd frontend && npm ci (this lane does not install on its own)"
  BUNDLE_DIR="${OPENSANDBOX_BUNDLE_DIR:-$WORKDIR/sdk-bundle}"
  mkdir -p "$BUNDLE_DIR"
  log "building SDK bundle -> $BUNDLE_DIR (frontend/src/sdk via tsc)"
  frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json --noEmit false --outDir "$BUNDLE_DIR" --rootDir frontend/src/sdk \
    || die "tsc SDK bundle build failed"
  printf '{"type":"module"}\n' > "$BUNDLE_DIR/package.json"
  export TASK195_SDK_BUNDLE_DIR="$BUNDLE_DIR"
  BUNDLE_SOURCE="built by lane into $BUNDLE_DIR"
fi
log "SDK bundle: $BUNDLE_SOURCE"

# ── ALSA prelude + sibling-binary freshen (TASK-326 contracts prelude) ──
if pkg-config --modversion alsa >/dev/null 2>&1; then
  log "alsa: pkg-config finds alsa, no shim needed"
else
  SHIM="$(mktemp -d)"
  LIB=""
  for d in /usr/lib64 /usr/lib /lib64 /lib; do
    if [ -e "$d/libasound.so.2" ]; then LIB="$d/libasound.so.2"; break; fi
  done
  if [ -n "$LIB" ]; then
    ln -s "$LIB" "$SHIM/libasound.so"
    printf 'prefix=/usr\nexec_prefix=${prefix}\nlibdir=%s\nincludedir=${prefix}/include\n\nName: alsa\nDescription: shim for bevy tests (runtime lib present, -dev absent)\nVersion: 1.2.0\nLibs: -L${libdir} -lasound\nCflags: -I${includedir}\n' "$SHIM" > "$SHIM/alsa.pc"
    export PKG_CONFIG_PATH="$SHIM${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    log "alsa shim created: PKG_CONFIG_PATH=$SHIM (libasound.so -> $LIB)"
  else
    log "WARN alsa: alsa.pc missing and no libasound.so.2 found; alsa-sys will fail with the real error"
  fi
fi
log "freshening sibling binaries: bld rust cargo build -p editor-bevy --locked"
bld rust cargo build -p editor-bevy --locked > "$WORKDIR/build-editor-bevy.log" 2>&1
BUILD_EXIT=$?
if [ "$BUILD_EXIT" != 0 ]; then
  tail -n 20 "$WORKDIR/build-editor-bevy.log" >&2
  die "editor-bevy build failed (exit $BUILD_EXIT; full log: $WORKDIR/build-editor-bevy.log)"
fi

# ── Run the 16 ignored provider tests ──
HEAD_SHA="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
START_S="$(date +%s.%N)"
log "RUN generators (--ignored, expect 5): TASK189_TEST_OPENSANDBOX_URL=$TASK189_TEST_OPENSANDBOX_URL bld rust cargo test -p editor-application --test generators --locked -- --ignored"
bld rust cargo test -p editor-application --test generators --locked -- --ignored > "$WORKDIR/generators.log" 2>&1
GEN_EXIT=$?
tail -n 5 "$WORKDIR/generators.log"
log "RUN code_mode (--ignored, expect 11): TASK195_SDK_BUNDLE_DIR=$TASK195_SDK_BUNDLE_DIR bld rust cargo test -p editor-application --test code_mode --locked -- --ignored"
bld rust cargo test -p editor-application --test code_mode --locked -- --ignored > "$WORKDIR/code_mode.log" 2>&1
CM_EXIT=$?
tail -n 5 "$WORKDIR/code_mode.log"
END_S="$(date +%s.%N)"
WALL_S="$(python3 -c "print(round($END_S - $START_S, 3))" 2>/dev/null || echo unknown)"

parse_counts() { # logfile -> "passed failed"
  python3 - "$1" <<'PY'
import re, sys
text = open(sys.argv[1], errors="replace").read()
passed = sum(int(m.group(1)) for m in re.finditer(r"test result: \w+\. (\d+) passed", text))
failed = sum(int(m.group(1)) for m in re.finditer(r"test result: \w+\. \d+ passed; (\d+) failed", text))
print(f"{passed} {failed}")
PY
}
read -r GEN_P GEN_F <<< "$(parse_counts "$WORKDIR/generators.log")"
read -r CM_P CM_F <<< "$(parse_counts "$WORKDIR/code_mode.log")"
TOTAL_P=$((GEN_P + CM_P)); TOTAL_F=$((GEN_F + CM_F))
RESULT="PASS"
[ "$GEN_EXIT" = 0 ] && [ "$CM_EXIT" = 0 ] && [ "$TOTAL_F" = 0 ] || RESULT="FAIL"
log "RESULT $RESULT: generators $GEN_P passed/$GEN_F failed (exit $GEN_EXIT), code_mode $CM_P passed/$CM_F failed (exit $CM_EXIT), total $TOTAL_P passed/$TOTAL_F failed, wall ${WALL_S}s"

mkdir -p "$(dirname "$EVIDENCE_OUT")"
python3 - "$EVIDENCE_OUT" <<PY
import json
rec = {
  "task": "TASK-333",
  "lane": "scripts/opensandbox-provider-tests.sh",
  "head": "$HEAD_SHA",
  "dateUtc": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "server": {"binary": "$SERVER_BIN", "version": "$SERVER_VERSION", "url": "http://127.0.0.1:$PORT", "workdir": "$WORKDIR"},
  "images": ["opensandbox/execd:release-1.3.0", "opensandbox/egress:release-1.3.0", "node:latest"],
  "sdkBundle": "$BUNDLE_SOURCE",
  "commands": [
    "bld rust cargo build -p editor-bevy --locked (sibling freshen)",
    "bld rust cargo test -p editor-application --test generators --locked -- --ignored",
    "bld rust cargo test -p editor-application --test code_mode --locked -- --ignored",
  ],
  "generators": {"passed": $GEN_P, "failed": $GEN_F, "exit": $GEN_EXIT, "expectedIgnored": 5},
  "code_mode": {"passed": $CM_P, "failed": $CM_F, "exit": $CM_EXIT, "expectedIgnored": 11},
  "totals": {"executed": $((TOTAL_P + TOTAL_F)), "passed": $TOTAL_P, "failed": $TOTAL_F, "expected": 16},
  "wallS": $WALL_S,
  "result": "$RESULT",
}
open("$EVIDENCE_OUT", "w").write(json.dumps(rec, indent=2) + "\n")
print("evidence written: $EVIDENCE_OUT")
PY

[ "$RESULT" = "PASS" ] && exit 0 || exit 1
